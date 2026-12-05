//! Guest records: finding a Guest, their visits and No-shows, Staff's notes.

mod common;

use common::*;
use jiff::{Timestamp, ToSpan};
use sqlx::PgPool;
use tablr_bookings::{
    BookingError, Outcome, Status, create_booking,
    day::bookings_on,
    lifecycle::{cancel, record_outcome},
    records::{GuestUpdate, guest_record, search_guests, update_guest},
};
use tablr_guests::Details;
use tablr_platform::db::Db;

/// 20:15 in Brussels on `weeks` Fridays after FRIDAY.
fn evening(weeks: i64) -> Timestamp {
    let t: Timestamp = "2027-01-15T19:15:00Z".parse().unwrap();
    t.checked_add((weeks * 7 * 24).hours()).unwrap()
}

#[sqlx::test(migrator = "tablr_platform::db::MIGRATOR")]
async fn a_guests_record_tells_how_their_visits_went(pool: PgPool) {
    let db = Db::from_pool(pool.clone());
    let r = restaurant(&db, SALLE).await;
    let on = |weeks: i64, arrival| {
        let mut b = online(2, arrival, marie());
        b.date = FRIDAY + (weeks * 7).days();
        b
    };
    let came = create_booking(&db, &r.public, on(0, at(19, 30)), now())
        .await
        .unwrap();
    let missed = create_booking(&db, &r.public, on(1, at(20, 0)), now())
        .await
        .unwrap();
    let called_off = create_booking(&db, &r.public, on(2, at(19, 0)), now())
        .await
        .unwrap();
    let coming = create_booking(&db, &r.public, on(3, at(19, 0)), now())
        .await
        .unwrap();
    record_outcome(&db, &r.staff, came.id, Some(Outcome::Arrived), evening(0))
        .await
        .unwrap();
    record_outcome(&db, &r.staff, missed.id, Some(Outcome::NoShow), evening(1))
        .await
        .unwrap();
    cancel(&db, &r.public, called_off.id, now()).await.unwrap();
    // The Restaurant calling one off is not the Guest's doing.
    let mut extra = online(2, at(19, 0), marie());
    extra.date = FRIDAY + 35.days();
    let theirs = create_booking(&db, &r.public, extra, now()).await.unwrap();
    cancel(&db, &r.staff, theirs.id, now()).await.unwrap();
    let jan = Details {
        name: "Jan Peeters".into(),
        email: Some("jan@example.be".into()),
        phone: Some("0476 11 22 33".into()),
    };
    create_booking(&db, &r.public, online(4, at(20, 0), jan), now())
        .await
        .unwrap();

    // Found by name, email or phone number, in any usual form.
    for query in ["dubois", "MARIE@", "0475 12 34", "+32475123456", "475123"] {
        let found = search_guests(&db, &r.staff, query).await.unwrap();
        assert_eq!(
            found.iter().map(|g| g.name.as_str()).collect::<Vec<_>>(),
            ["Marie Dubois"],
            "{query}"
        );
    }
    assert!(
        search_guests(&db, &r.staff, "nobody")
            .await
            .unwrap()
            .is_empty()
    );
    assert!(
        search_guests(&db, &r.staff, "50%")
            .await
            .unwrap()
            .is_empty()
    );
    // With nothing typed, the latest booked first: Marie's goes furthest.
    let all = search_guests(&db, &r.staff, " ").await.unwrap();
    assert_eq!(
        all.iter().map(|g| g.name.as_str()).collect::<Vec<_>>(),
        ["Marie Dubois", "Jan Peeters"]
    );

    let marie = &all[0];
    let record = guest_record(&db, &r.staff, marie.id).await.unwrap();
    assert_eq!(
        (
            record.guest.visits,
            record.guest.no_shows,
            record.guest.cancellations
        ),
        (1, 1, 1)
    );
    assert_eq!(record.guest.last_visit, Some(FRIDAY));
    assert_eq!(
        record.history.iter().map(|h| h.id).collect::<Vec<_>>(),
        [theirs.id, coming.id, called_off.id, missed.id, came.id]
    );
    assert_eq!(record.history[2].status, Status::Cancelled);
    assert_eq!(record.history[3].outcome, Some(Outcome::NoShow));

    // The day view shows it at a glance, for her next Booking.
    let next = bookings_on(&db, &r.staff, FRIDAY + 21.days())
        .await
        .unwrap();
    let brief = next[0].guest.as_ref().unwrap();
    assert_eq!((brief.visits, brief.no_shows), (1, 1));

    // Neither the public nor another Restaurant see it.
    assert!(matches!(
        guest_record(&db, &r.public, marie.id).await,
        Err(BookingError::Forbidden)
    ));
    let other = restaurant(&db, SALLE).await;
    assert!(matches!(
        guest_record(&db, &other.staff, marie.id).await,
        Err(BookingError::NotFound)
    ));
    assert!(
        search_guests(&db, &other.staff, "")
            .await
            .unwrap()
            .is_empty()
    );
}

#[sqlx::test(migrator = "tablr_platform::db::MIGRATOR")]
async fn staff_correct_a_guest_and_keep_a_note(pool: PgPool) {
    let db = Db::from_pool(pool.clone());
    let r = restaurant(&db, SALLE).await;
    create_booking(&db, &r.public, online(2, at(19, 30), marie()), now())
        .await
        .unwrap();
    let mut jan = online(
        2,
        at(20, 0),
        Details {
            name: "Jan Peeters".into(),
            email: Some("jan@example.be".into()),
            phone: Some("0476 11 22 33".into()),
        },
    );
    jan.date = FRIDAY + 1.days();
    create_booking(&db, &r.public, jan, now()).await.unwrap();
    let marie = search_guests(&db, &r.staff, "marie").await.unwrap()[0].id;

    let changed = update_guest(
        &db,
        &r.staff,
        marie,
        GuestUpdate {
            name: " Marie Dubois-Lambert ".into(),
            email: Some("Marie.Dubois@Example.be".into()),
            phone: Some("0475 12 34 56".into()),
            note: Some("Préfère la terrasse".into()),
        },
    )
    .await
    .unwrap();
    assert_eq!(changed.guest.name, "Marie Dubois-Lambert");
    assert_eq!(
        changed.guest.email.as_deref(),
        Some("marie.dubois@example.be")
    );
    assert_eq!(changed.guest.note.as_deref(), Some("Préfère la terrasse"));
    let day = bookings_on(&db, &r.staff, FRIDAY).await.unwrap();
    assert_eq!(
        day[0].guest.as_ref().unwrap().note.as_deref(),
        Some("Préfère la terrasse")
    );

    // Jan's number belongs to Jan.
    let refused = update_guest(
        &db,
        &r.staff,
        marie,
        GuestUpdate {
            name: "Marie".into(),
            phone: Some("+32476112233".into()),
            ..GuestUpdate::default()
        },
    )
    .await;
    assert!(matches!(refused, Err(BookingError::Invalid(m)) if m.contains("phone")));

    let logged: Vec<(String, serde_json::Value)> =
        sqlx::query_as("SELECT action, details FROM audit_log WHERE action = 'guest.changed'")
            .fetch_all(&pool)
            .await
            .unwrap();
    assert_eq!(logged.len(), 1);
    assert_eq!(
        logged[0].1["fields"],
        serde_json::json!(["name", "email", "note"])
    );
}
