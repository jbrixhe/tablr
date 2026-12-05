//! Keeping Guests' personal data no longer than needed (M8).

mod common;

use common::*;
use jiff::Timestamp;
use sqlx::PgPool;
use tablr_bookings::{
    BookingError, create_booking,
    lifecycle::cancel,
    privacy::{ANONYMOUS, anonymise_lapsed, erase_guest, erase_old_notes},
    records::{GuestUpdate, guest_record, search_guests, update_guest},
};
use tablr_guests::Details;
use tablr_platform::{
    actor::{Actor, PersonId, Role, Who},
    audit,
    db::Db,
};

fn ts(s: &str) -> Timestamp {
    s.parse().unwrap()
}

#[sqlx::test(migrator = "tablr_platform::db::MIGRATOR")]
async fn notes_and_private_links_go_30_days_after_the_visit(pool: PgPool) {
    let db = Db::from_pool(pool.clone());
    let r = restaurant(&db, SALLE).await;
    let mut b = online(2, at(19, 30), marie());
    b.note = Some("Allergic to nuts".into());
    let booking = create_booking(&db, &r.public, b, now()).await.unwrap();
    let left = || async {
        let note: Option<String> = sqlx::query_scalar("SELECT note FROM bookings WHERE id = $1")
            .bind(booking.id)
            .fetch_one(&pool)
            .await
            .unwrap();
        let links: i64 =
            sqlx::query_scalar("SELECT count(*) FROM manage_links WHERE booking_id = $1")
                .bind(booking.id)
                .fetch_one(&pool)
                .await
                .unwrap();
        (note.is_some(), links)
    };
    assert_eq!(left().await, (true, 1));

    // The visit was Friday 15 January: 29 days later, still kept.
    erase_old_notes(&db, ts("2027-02-13T12:00:00Z"))
        .await
        .unwrap();
    assert_eq!(left().await, (true, 1));
    assert_eq!(
        erase_old_notes(&db, ts("2027-02-16T12:00:00Z"))
            .await
            .unwrap(),
        1
    );
    assert_eq!(left().await, (false, 0));
    // The Booking itself stays.
    assert_eq!(
        guest_record(&db, &r.staff, booking.guest.unwrap())
            .await
            .unwrap()
            .history
            .len(),
        1
    );
}

#[sqlx::test(migrator = "tablr_platform::db::MIGRATOR")]
async fn a_guest_is_anonymised_24_months_after_their_last_booking(pool: PgPool) {
    let db = Db::from_pool(pool.clone());
    let r = restaurant(&db, SALLE).await;
    let marie_booking = create_booking(&db, &r.public, online(2, at(19, 30), marie()), now())
        .await
        .unwrap();
    // Jan came back a year later: his record stays.
    let jan = Details {
        name: "Jan Peeters".into(),
        email: Some("jan@example.be".into()),
        phone: Some("0476 11 22 33".into()),
    };
    let jans = create_booking(&db, &r.public, online(2, at(20, 0), jan), now())
        .await
        .unwrap();
    sqlx::query(
        "UPDATE bookings SET seating_date = seating_date + 364,
            seating_starts = seating_starts + interval '364 days',
            seating_ends = seating_ends + interval '364 days',
            arrival_at = arrival_at + interval '364 days'
         WHERE id = $1",
    )
    .bind(jans.id)
    .execute(&pool)
    .await
    .unwrap();

    assert_eq!(
        anonymise_lapsed(&db, ts("2028-12-01T00:00:00Z"))
            .await
            .unwrap(),
        0
    );
    assert_eq!(
        anonymise_lapsed(&db, ts("2029-02-01T00:00:00Z"))
            .await
            .unwrap(),
        1
    );
    // Running again changes nothing.
    assert_eq!(
        anonymise_lapsed(&db, ts("2029-02-01T00:00:00Z"))
            .await
            .unwrap(),
        0
    );

    let record = guest_record(&db, &r.staff, marie_booking.guest.unwrap())
        .await
        .unwrap();
    assert_eq!(record.guest.name, ANONYMOUS);
    assert_eq!(
        (record.guest.email.as_deref(), record.guest.phone.as_deref()),
        (None, None)
    );
    // Her visit still counts, without her.
    assert_eq!(record.history.len(), 1);
    let contact: (Option<String>, Option<String>) =
        sqlx::query_as("SELECT contact_name, contact_email FROM bookings WHERE id = $1")
            .bind(marie_booking.id)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(contact, (None, None));
    let names: Vec<String> = search_guests(&db, &r.staff, "")
        .await
        .unwrap()
        .into_iter()
        .map(|g| g.name)
        .collect();
    assert_eq!(names, ["Jan Peeters"]);
    let logged: Vec<(String, Option<uuid::Uuid>)> = sqlx::query_as(
        "SELECT action, person_id FROM audit_log WHERE action = 'guests.anonymised'",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(logged, [("guests.anonymised".to_owned(), None)]);
}

#[sqlx::test(migrator = "tablr_platform::db::MIGRATOR")]
async fn a_manager_deletes_a_guest_at_their_request(pool: PgPool) {
    let db = Db::from_pool(pool.clone());
    let r = restaurant(&db, SALLE).await;
    let booking = create_booking(&db, &r.public, online(2, at(19, 30), marie()), now())
        .await
        .unwrap();
    let guest = booking.guest.unwrap();
    let unconfirmed = Actor {
        confirmed: false,
        ..r.manager
    };

    assert!(matches!(
        erase_guest(&db, &r.staff, guest, now()).await,
        Err(BookingError::Forbidden)
    ));
    assert!(matches!(
        erase_guest(&db, &unconfirmed, guest, now()).await,
        Err(BookingError::NeedsConfirmation)
    ));
    // Her Booking to come must be cancelled first.
    assert!(matches!(
        erase_guest(&db, &r.manager, guest, now()).await,
        Err(BookingError::Invalid(_))
    ));
    cancel(&db, &r.staff, booking.id, now()).await.unwrap();
    erase_guest(&db, &r.manager, guest, now()).await.unwrap();
    // Twice is fine.
    erase_guest(&db, &r.manager, guest, now()).await.unwrap();

    let record = guest_record(&db, &r.staff, guest).await.unwrap();
    assert_eq!(record.guest.name, ANONYMOUS);
    assert_eq!(record.guest.email, None);
    let links: i64 = sqlx::query_scalar("SELECT count(*) FROM manage_links")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(links, 0);
    // Nobody puts her details back on the anonymised record.
    let back = GuestUpdate {
        name: "Marie Dubois".into(),
        ..GuestUpdate::default()
    };
    assert!(matches!(
        update_guest(&db, &r.staff, guest, back).await,
        Err(BookingError::NotFound)
    ));
    let logged: Vec<String> =
        sqlx::query_scalar("SELECT action FROM audit_log WHERE action = 'guest.erased'")
            .fetch_all(&pool)
            .await
            .unwrap();
    assert_eq!(logged.len(), 1);
    // A Manager of another Restaurant does not find her.
    let elsewhere = restaurant(&db, SALLE).await;
    let stranger = Actor {
        who: Who::Member {
            person: PersonId::new(),
            role: Role::Manager,
        },
        ..elsewhere.manager
    };
    assert!(matches!(
        erase_guest(&db, &stranger, guest, now()).await,
        Err(BookingError::NotFound)
    ));
}

#[sqlx::test(migrator = "tablr_platform::db::MIGRATOR")]
async fn the_audit_log_keeps_12_months(pool: PgPool) {
    let db = Db::from_pool(pool.clone());
    let r = restaurant(&db, SALLE).await;
    let booking = create_booking(&db, &r.public, online(2, at(19, 30), marie()), now())
        .await
        .unwrap();
    cancel(&db, &r.staff, booking.id, now()).await.unwrap();
    erase_guest(&db, &r.manager, booking.guest.unwrap(), now())
        .await
        .unwrap();
    let count = || async {
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM audit_log")
            .fetch_one(&pool)
            .await
            .unwrap()
    };
    let before = count().await;
    assert!(before > 0);
    // Entries are stamped by the database clock: look a year past today.
    let in_a_year = Timestamp::now()
        .checked_add(jiff::SignedDuration::from_hours(24 * 364))
        .unwrap();
    assert_eq!(audit::forget_old(&db, in_a_year).await.unwrap(), 0);
    let in_13_months = Timestamp::now()
        .checked_add(jiff::SignedDuration::from_hours(24 * 396))
        .unwrap();
    assert_eq!(
        audit::forget_old(&db, in_13_months).await.unwrap() as i64,
        before
    );
    assert_eq!(count().await, 0);
}
