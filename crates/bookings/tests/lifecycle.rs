//! A Booking's life after it is made, through the database.

mod common;

use common::*;
use jiff::{SignedDuration, Timestamp, civil::date};
use sqlx::PgPool;
use tablr_bookings::{
    BookingError, NewBooking, Outcome, Source, Status, create_booking,
    lifecycle::{Ended, booking, cancel, confirm, decline, expire_due, record_outcome, verify},
};
use tablr_platform::{actor::Privileged, db::Db};
use tablr_restaurants::rules::{BookingRules, set_booking_rules};

const JOB: Privileged = Privileged::Job { name: "test" };

fn ts(s: &str) -> Timestamp {
    s.parse().unwrap()
}

/// Friday's dinner starts at 19:00 in Brussels.
fn during_service(hh_mm: &str) -> Timestamp {
    ts(&format!("2027-01-15T{hh_mm}:00+01:00"))
}

fn ai(party_size: i32) -> NewBooking {
    NewBooking {
        source: Source::AiAssistant,
        ..online(party_size, at(19, 0), marie())
    }
}

#[sqlx::test(migrator = "tablr_platform::db::MIGRATOR")]
async fn staff_confirm_a_pending_booking(pool: PgPool) {
    let db = Db::from_pool(pool);
    let r = restaurant(&db, SALLE).await;
    let b = create_booking(&db, &r.public, online(8, at(19, 30), marie()), now())
        .await
        .unwrap();
    assert!(matches!(
        confirm(&db, &r.public, b.id, None, now()).await,
        Err(BookingError::Forbidden)
    ));
    let confirmed = confirm(&db, &r.staff, b.id, None, now()).await.unwrap();
    assert_eq!(confirmed.status, Status::Confirmed);
    assert_eq!(confirmed.expires_at, None);
    assert_eq!(confirmed.tables, b.tables);
    assert!(matches!(
        confirm(&db, &r.staff, b.id, None, now()).await,
        Err(BookingError::NotNow(Status::Confirmed))
    ));
}

#[sqlx::test(migrator = "tablr_platform::db::MIGRATOR")]
async fn an_oversized_party_is_confirmed_with_the_tables_staff_choose(pool: PgPool) {
    // Q71: 10 people, no Table or Combination seats them.
    let db = Db::from_pool(pool);
    let r = restaurant(&db, SALLE).await;
    let b = create_booking(&db, &r.public, online(10, at(19, 30), marie()), now())
        .await
        .unwrap();
    assert!(b.tables.is_empty());
    let t = |names: &[&str]| -> Vec<_> { names.iter().map(|n| r.tables[n]).collect() };
    for wrong in [
        None,
        Some(t(&["T1"])),
        Some(t(&["T3", "T4"])),
        Some(t(&["T1", "T1"])),
    ] {
        assert!(matches!(
            confirm(&db, &r.staff, b.id, wrong, now()).await,
            Err(BookingError::Invalid(_))
        ));
    }
    let confirmed = confirm(
        &db,
        &r.staff,
        b.id,
        Some(t(&["T1", "T2", "T3", "T4"])),
        now(),
    )
    .await
    .unwrap();
    assert_eq!(
        (confirmed.status, confirmed.tables.len()),
        (Status::Confirmed, 4)
    );
    // All four are now held.
    assert!(matches!(
        create_booking(&db, &r.staff, walk_in(2, at(19, 0)), now()).await,
        Err(BookingError::Full)
    ));
}

#[sqlx::test(migrator = "tablr_platform::db::MIGRATOR")]
async fn staff_cannot_give_tables_that_are_taken(pool: PgPool) {
    let db = Db::from_pool(pool);
    let r = restaurant(&db, SALLE).await;
    create_booking(&db, &r.staff, walk_in(2, at(19, 0)), now())
        .await
        .unwrap(); // takes T1
    let b = create_booking(&db, &r.public, online(10, at(19, 30), marie()), now())
        .await
        .unwrap();
    let all: Vec<_> = ["T1", "T2", "T3", "T4"]
        .iter()
        .map(|n| r.tables[n])
        .collect();
    assert!(matches!(
        confirm(&db, &r.staff, b.id, Some(all), now()).await,
        Err(BookingError::TablesTaken)
    ));
    assert_eq!(
        booking(&db, &r.staff, b.id).await.unwrap().status,
        Status::Pending
    );
}

#[sqlx::test(migrator = "tablr_platform::db::MIGRATOR")]
async fn declining_frees_the_tables(pool: PgPool) {
    let db = Db::from_pool(pool);
    let r = restaurant(&db, SALLE).await;
    let b = create_booking(&db, &r.public, online(8, at(19, 30), marie()), now())
        .await
        .unwrap();
    let declined = decline(&db, &r.staff, b.id, now()).await.unwrap();
    assert_eq!(declined.status, Status::Declined);
    let next = create_booking(&db, &r.staff, walk_in(5, at(19, 0)), now())
        .await
        .unwrap();
    assert_eq!(next.tables, b.tables);
}

#[sqlx::test(migrator = "tablr_platform::db::MIGRATOR")]
async fn guests_cancel_before_the_change_cutoff_staff_any_time(pool: PgPool) {
    let db = Db::from_pool(pool);
    let r = restaurant(&db, SALLE).await;
    set_booking_rules(
        &db,
        &r.manager,
        BookingRules {
            change_cutoff_minutes: Some(24 * 60),
            ..BookingRules::default()
        },
    )
    .await
    .unwrap();
    let early = create_booking(&db, &r.public, online(2, at(19, 0), marie()), now())
        .await
        .unwrap();
    let cancelled = cancel(&db, &r.public, early.id, now()).await.unwrap();
    assert_eq!(cancelled.status, Status::Cancelled);
    // Its Table is free again.
    let late = create_booking(&db, &r.public, online(2, at(20, 0), marie()), now())
        .await
        .unwrap();
    assert_eq!(late.tables, early.tables);

    // Friday morning is within 24 hours of the Seating: the Guest must call.
    let friday_morning = ts("2027-01-15T09:00:00Z");
    assert!(matches!(
        cancel(&db, &r.public, late.id, friday_morning).await,
        Err(BookingError::TooLateToChange)
    ));
    cancel(&db, &r.staff, late.id, friday_morning)
        .await
        .unwrap();
    assert!(matches!(
        cancel(&db, &r.staff, late.id, friday_morning).await,
        Err(BookingError::NotNow(Status::Cancelled))
    ));
}

#[sqlx::test(migrator = "tablr_platform::db::MIGRATOR")]
async fn without_a_change_cutoff_guests_cancel_until_the_seating_starts(pool: PgPool) {
    let db = Db::from_pool(pool);
    let r = restaurant(&db, SALLE).await;
    let b = create_booking(&db, &r.public, online(2, at(20, 0), marie()), now())
        .await
        .unwrap();
    assert!(matches!(
        cancel(&db, &r.public, b.id, during_service("19:00")).await,
        Err(BookingError::TooLateToChange)
    ));
    cancel(&db, &r.public, b.id, during_service("18:59"))
        .await
        .unwrap();
}

#[sqlx::test(migrator = "tablr_platform::db::MIGRATOR")]
async fn an_ai_assistant_booking_confirmed_in_time(pool: PgPool) {
    let db = Db::from_pool(pool);
    let r = restaurant(&db, SALLE).await;
    let b = create_booking(&db, &r.public, ai(2), now()).await.unwrap();
    let in_time = now() + SignedDuration::from_mins(10);
    let v = verify(&db, &r.public, b.id, in_time).await.unwrap();
    assert_eq!((v.status, v.expires_at), (Status::Confirmed, None));

    // A large party still needs Staff once the Guest confirms.
    let r2 = restaurant(&db, SALLE).await;
    let b = create_booking(&db, &r2.public, ai(8), now()).await.unwrap();
    let v = verify(&db, &r2.public, b.id, in_time).await.unwrap();
    assert_eq!(v.status, Status::Pending);
    assert_eq!(v.expires_at, Some(in_time + SignedDuration::from_hours(24)));
}

#[sqlx::test(migrator = "tablr_platform::db::MIGRATOR")]
async fn an_ai_assistant_booking_confirmed_too_late_has_expired(pool: PgPool) {
    let db = Db::from_pool(pool);
    let r = restaurant(&db, SALLE).await;
    let b = create_booking(&db, &r.public, ai(2), now()).await.unwrap();
    let too_late = now() + SignedDuration::from_mins(16);
    assert!(matches!(
        verify(&db, &r.public, b.id, too_late).await,
        Err(BookingError::NotNow(Status::Expired))
    ));
    assert_eq!(
        booking(&db, &r.staff, b.id).await.unwrap().status,
        Status::Expired
    );
    // Its Table is free.
    let next = create_booking(&db, &r.staff, walk_in(2, at(19, 0)), too_late)
        .await
        .unwrap();
    assert_eq!(next.tables, b.tables);
}

#[sqlx::test(migrator = "tablr_platform::db::MIGRATOR")]
async fn a_no_show_frees_the_table_for_the_rest_of_the_seating(pool: PgPool) {
    // Q79.
    let db = Db::from_pool(pool);
    let r = restaurant(&db, &[("T1", 1, 2)]).await;
    let b = create_booking(&db, &r.public, online(2, at(19, 30), marie()), now())
        .await
        .unwrap();
    assert!(matches!(
        record_outcome(
            &db,
            &r.staff,
            b.id,
            Some(Outcome::NoShow),
            during_service("18:30")
        )
        .await,
        Err(BookingError::Invalid(_))
    ));
    let no_show = record_outcome(
        &db,
        &r.staff,
        b.id,
        Some(Outcome::NoShow),
        during_service("20:15"),
    )
    .await
    .unwrap();
    assert_eq!(no_show.outcome, Some(Outcome::NoShow));
    assert_eq!(
        no_show.tables, b.tables,
        "the record of which Table it had stays"
    );

    // A walk-in takes the freed Table…
    let walk = create_booking(
        &db,
        &r.staff,
        walk_in(2, at(20, 20)),
        during_service("20:20"),
    )
    .await
    .unwrap();
    // …so the late Guest cannot get it back.
    assert!(matches!(
        record_outcome(
            &db,
            &r.staff,
            b.id,
            Some(Outcome::Arrived),
            during_service("20:30")
        )
        .await,
        Err(BookingError::TablesTaken)
    ));
    // Once the walk-in leaves (cancelled here), Arrived holds the Table again.
    cancel(&db, &r.staff, walk.id, during_service("20:35"))
        .await
        .unwrap();
    let arrived = record_outcome(
        &db,
        &r.staff,
        b.id,
        Some(Outcome::Arrived),
        during_service("20:40"),
    )
    .await
    .unwrap();
    assert_eq!(arrived.outcome, Some(Outcome::Arrived));
    assert!(matches!(
        create_booking(
            &db,
            &r.staff,
            walk_in(2, at(20, 45)),
            during_service("20:45")
        )
        .await,
        Err(BookingError::Full)
    ));
    // An outcome is recorded, so the Booking can no longer be cancelled.
    assert!(matches!(
        cancel(&db, &r.staff, b.id, during_service("21:00")).await,
        Err(BookingError::NotNow(Status::Confirmed))
    ));
}

#[sqlx::test(migrator = "tablr_platform::db::MIGRATOR")]
async fn overdue_bookings_end_on_their_own_across_restaurants(pool: PgPool) {
    let db = Db::from_pool(pool);
    let r1 = restaurant(&db, SALLE).await;
    let r2 = restaurant(&db, SALLE).await;
    let unverified = create_booking(&db, &r1.public, ai(2), now()).await.unwrap();
    let pending = create_booking(&db, &r2.public, online(8, at(19, 30), marie()), now())
        .await
        .unwrap();
    let confirmed = create_booking(
        &db,
        &r2.public,
        NewBooking {
            date: date(2027, 1, 16),
            ..online(2, at(19, 0), marie())
        },
        now(),
    )
    .await
    .unwrap();

    assert_eq!(
        expire_due(&db, &JOB, now()).await.unwrap(),
        Ended::default()
    );
    let in_20_minutes = now() + SignedDuration::from_mins(20);
    assert_eq!(
        expire_due(&db, &JOB, in_20_minutes).await.unwrap(),
        Ended {
            expired: 1,
            declined: 0
        }
    );
    let tomorrow = now() + SignedDuration::from_hours(25);
    assert_eq!(
        expire_due(&db, &JOB, tomorrow).await.unwrap(),
        Ended {
            expired: 0,
            declined: 1
        }
    );
    assert_eq!(
        booking(&db, &r1.staff, unverified.id).await.unwrap().status,
        Status::Expired
    );
    assert_eq!(
        booking(&db, &r2.staff, pending.id).await.unwrap().status,
        Status::Declined
    );
    assert_eq!(
        booking(&db, &r2.staff, confirmed.id).await.unwrap().status,
        Status::Confirmed
    );
    // The declined party's Tables are free again.
    let next = create_booking(&db, &r2.staff, walk_in(5, at(19, 0)), tomorrow)
        .await
        .unwrap();
    assert_eq!(next.tables, pending.tables);
    // Nothing is due twice.
    assert_eq!(
        expire_due(&db, &JOB, tomorrow).await.unwrap(),
        Ended::default()
    );
}

#[sqlx::test(migrator = "tablr_platform::db::MIGRATOR")]
async fn a_booking_is_only_found_in_its_own_restaurant(pool: PgPool) {
    let db = Db::from_pool(pool);
    let r1 = restaurant(&db, SALLE).await;
    let r2 = restaurant(&db, SALLE).await;
    let b = create_booking(&db, &r1.public, online(2, at(19, 0), marie()), now())
        .await
        .unwrap();
    for result in [
        booking(&db, &r2.staff, b.id).await,
        cancel(&db, &r2.staff, b.id, now()).await,
        decline(&db, &r2.staff, b.id, now()).await,
    ] {
        assert!(matches!(result, Err(BookingError::NotFound)));
    }
}
