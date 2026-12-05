//! Changing a Booking, through the database.

mod common;

use common::*;
use jiff::{Timestamp, civil::date};
use sqlx::PgPool;
use tablr_bookings::{
    BookingError, NewBooking, Source, Status,
    changes::{Change, change_booking},
    create_booking,
    lifecycle::{booking, cancel},
};
use tablr_platform::db::Db;
use tablr_restaurants::rules::{BookingRules, set_booking_rules};

fn party(n: i32) -> Change {
    Change {
        party_size: Some(n),
        ..Change::default()
    }
}

#[sqlx::test(migrator = "tablr_platform::db::MIGRATOR")]
async fn a_smaller_party_keeps_its_table(pool: PgPool) {
    let db = Db::from_pool(pool);
    let r = restaurant(&db, SALLE).await;
    let b = create_booking(&db, &r.public, online(2, at(19, 0), marie()), now())
        .await
        .unwrap();
    let changed = change_booking(&db, &r.public, b.id, party(1), now())
        .await
        .unwrap();
    assert_eq!((changed.party_size, changed.status), (1, Status::Confirmed));
    assert_eq!(changed.tables, b.tables);
    assert_eq!(changed.arrival_at, b.arrival_at);
}

#[sqlx::test(migrator = "tablr_platform::db::MIGRATOR")]
async fn a_larger_party_moves_to_a_table_that_fits_and_frees_the_old_one(pool: PgPool) {
    let db = Db::from_pool(pool);
    let r = restaurant(&db, SALLE).await;
    let b = create_booking(&db, &r.public, online(2, at(19, 0), marie()), now())
        .await
        .unwrap();
    let changed = change_booking(&db, &r.public, b.id, party(4), now())
        .await
        .unwrap();
    assert_eq!(changed.tables, [r.tables["T3"]]);
    let walk = create_booking(&db, &r.staff, walk_in(2, at(19, 0)), now())
        .await
        .unwrap();
    assert_eq!(walk.tables, [r.tables["T1"]], "T1 is free again");
}

#[sqlx::test(migrator = "tablr_platform::db::MIGRATOR")]
async fn guests_cannot_grow_a_confirmed_booking_to_the_approval_threshold(pool: PgPool) {
    // D3: Pending could end in a decline, losing the Booking the Guest has.
    let db = Db::from_pool(pool);
    let r = restaurant(&db, SALLE).await;
    let b = create_booking(&db, &r.public, online(4, at(19, 0), marie()), now())
        .await
        .unwrap();
    assert!(matches!(
        change_booking(&db, &r.public, b.id, party(8), now()).await,
        Err(BookingError::NeedsApproval)
    ));
    assert_eq!(booking(&db, &r.staff, b.id).await.unwrap(), b);
    // Staff making the same change keep it Confirmed.
    let s = create_booking(
        &db,
        &r.staff,
        NewBooking {
            date: date(2027, 1, 16),
            ..walk_in(4, at(19, 0))
        },
        now(),
    )
    .await
    .unwrap();
    let changed = change_booking(&db, &r.staff, s.id, party(8), now())
        .await
        .unwrap();
    assert_eq!(changed.status, Status::Confirmed);
    assert_eq!(changed.tables.len(), 2);
}

#[sqlx::test(migrator = "tablr_platform::db::MIGRATOR")]
async fn a_pending_booking_may_still_change(pool: PgPool) {
    let db = Db::from_pool(pool);
    let r = restaurant(&db, SALLE).await;
    let b = create_booking(&db, &r.public, online(8, at(19, 0), marie()), now())
        .await
        .unwrap();
    assert_eq!(b.status, Status::Pending);
    let smaller = change_booking(&db, &r.public, b.id, party(7), now())
        .await
        .unwrap();
    assert_eq!(
        smaller.status,
        Status::Confirmed,
        "below the threshold again"
    );
    let pending = create_booking(
        &db,
        &r.public,
        NewBooking {
            date: date(2027, 1, 16),
            ..online(8, at(19, 0), marie())
        },
        now(),
    )
    .await
    .unwrap();
    let later = change_booking(
        &db,
        &r.public,
        pending.id,
        Change {
            arrival: Some(at(20, 0)),
            ..Change::default()
        },
        now(),
    )
    .await
    .unwrap();
    assert_eq!(later.status, Status::Pending);
    assert!(later.expires_at.is_some());
}

#[sqlx::test(migrator = "tablr_platform::db::MIGRATOR")]
async fn moving_to_another_day_frees_the_first(pool: PgPool) {
    let db = Db::from_pool(pool);
    let r = restaurant(&db, &[("T1", 1, 2)]).await;
    let b = create_booking(&db, &r.public, online(2, at(19, 0), marie()), now())
        .await
        .unwrap();
    let saturday = Change {
        date: Some(date(2027, 1, 16)),
        arrival: Some(at(20, 0)),
        ..Change::default()
    };
    let moved = change_booking(&db, &r.public, b.id, saturday, now())
        .await
        .unwrap();
    assert_eq!(moved.seating.date, date(2027, 1, 16));
    assert_eq!(
        moved.arrival_at,
        "2027-01-16T19:00:00Z".parse::<Timestamp>().unwrap()
    );
    create_booking(&db, &r.staff, walk_in(2, at(19, 0)), now())
        .await
        .expect("Friday's only Table is free again");
}

#[sqlx::test(migrator = "tablr_platform::db::MIGRATOR")]
async fn a_change_that_does_not_fit_leaves_the_booking_as_it_was(pool: PgPool) {
    let db = Db::from_pool(pool);
    let r = restaurant(&db, &[("T1", 1, 2)]).await;
    let friday = create_booking(&db, &r.public, online(2, at(19, 0), marie()), now())
        .await
        .unwrap();
    create_booking(
        &db,
        &r.staff,
        NewBooking {
            date: date(2027, 1, 16),
            ..walk_in(2, at(19, 0))
        },
        now(),
    )
    .await
    .unwrap();
    let to_saturday = Change {
        date: Some(date(2027, 1, 16)),
        ..Change::default()
    };
    assert!(matches!(
        change_booking(&db, &r.public, friday.id, to_saturday, now()).await,
        Err(BookingError::Full)
    ));
    let unchanged = booking(&db, &r.staff, friday.id).await.unwrap();
    assert_eq!(unchanged, friday);
    // Its Table is still held.
    assert!(matches!(
        create_booking(&db, &r.staff, walk_in(2, at(19, 0)), now()).await,
        Err(BookingError::Full)
    ));
}

#[sqlx::test(migrator = "tablr_platform::db::MIGRATOR")]
async fn guests_pick_an_offered_time_and_respect_the_change_cutoff(pool: PgPool) {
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
    let b = create_booking(&db, &r.public, online(2, at(19, 0), marie()), now())
        .await
        .unwrap();
    let odd_time = Change {
        arrival: Some(at(19, 7)),
        ..Change::default()
    };
    assert!(matches!(
        change_booking(&db, &r.public, b.id, odd_time.clone(), now()).await,
        Err(BookingError::NoSuchArrival)
    ));
    change_booking(&db, &r.staff, b.id, odd_time, now())
        .await
        .unwrap();

    let friday_morning: Timestamp = "2027-01-15T09:00:00Z".parse().unwrap();
    assert!(matches!(
        change_booking(&db, &r.public, b.id, party(1), friday_morning).await,
        Err(BookingError::TooLateToChange)
    ));
    change_booking(&db, &r.staff, b.id, party(1), friday_morning)
        .await
        .unwrap();
}

#[sqlx::test(migrator = "tablr_platform::db::MIGRATOR")]
async fn a_guest_cannot_move_onto_a_seating_they_already_booked(pool: PgPool) {
    // Q76, through a change.
    let db = Db::from_pool(pool);
    let r = restaurant(&db, SALLE).await;
    create_booking(&db, &r.public, online(2, at(19, 0), marie()), now())
        .await
        .unwrap();
    let saturday = create_booking(
        &db,
        &r.public,
        NewBooking {
            date: date(2027, 1, 16),
            ..online(2, at(19, 0), marie())
        },
        now(),
    )
    .await
    .unwrap();
    let to_friday = Change {
        date: Some(date(2027, 1, 15)),
        ..Change::default()
    };
    assert!(matches!(
        change_booking(&db, &r.public, saturday.id, to_friday, now()).await,
        Err(BookingError::AlreadyBooked)
    ));
}

#[sqlx::test(migrator = "tablr_platform::db::MIGRATOR")]
async fn only_pending_and_confirmed_bookings_change(pool: PgPool) {
    let db = Db::from_pool(pool);
    let r = restaurant(&db, SALLE).await;
    let b = create_booking(&db, &r.public, online(2, at(19, 0), marie()), now())
        .await
        .unwrap();
    cancel(&db, &r.public, b.id, now()).await.unwrap();
    assert!(matches!(
        change_booking(&db, &r.staff, b.id, party(1), now()).await,
        Err(BookingError::NotNow(Status::Cancelled))
    ));
    let ai = create_booking(
        &db,
        &r.public,
        NewBooking {
            source: Source::AiAssistant,
            ..online(2, at(20, 0), marie())
        },
        now(),
    )
    .await
    .unwrap();
    assert!(matches!(
        change_booking(&db, &r.public, ai.id, party(1), now()).await,
        Err(BookingError::NotNow(Status::Unverified))
    ));
}
