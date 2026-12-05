//! Creating Bookings, through the database.

use std::collections::HashMap;

use jiff::{
    SignedDuration, Timestamp,
    civil::{Date, Time, Weekday, date, time},
};
use sqlx::PgPool;
use tablr_bookings::{BookingError, NewBooking, Source, Status, create_booking};
use tablr_guests::Details;
use tablr_platform::{
    actor::{Actor, PersonId, Privileged, Role, Who},
    db::{Db, unisolated_tables},
};
use tablr_restaurants::{
    layout::{
        NewRestaurant, PartySizes, TableId, add_area, add_combination, add_table, create_restaurant,
    },
    schedule::{Seating, set_weekly_seatings},
    text::Translated,
};

const AGENCY: Privileged = Privileged::Agency {
    person: PersonId(uuid::Uuid::nil()),
};

struct Restaurant {
    manager: Actor,
    staff: Actor,
    public: Actor,
    tables: HashMap<&'static str, TableId>,
}

/// Salle: T1, T2 (1–2), T3, T4 (2–4), Combination T3+T4 (5–8); Terrasse: T10
/// (1–2). Dinner every day 19:00–23:00, Last Arrival 21:30.
async fn restaurant(db: &Db, tables: &[(&'static str, i32, i32)]) -> Restaurant {
    let r = create_restaurant(
        db,
        &AGENCY,
        NewRestaurant {
            name: "Chez Marie".into(),
            time_zone: None,
            languages: None,
        },
    )
    .await
    .unwrap();
    let member = |role| Actor {
        restaurant: r.id,
        who: Who::Member {
            person: PersonId::new(),
            role,
        },
    };
    let manager = member(Role::Manager);
    let salle = add_area(db, &manager, Translated::of([("fr", "Salle")]))
        .await
        .unwrap()
        .id;
    let mut ids = HashMap::new();
    for &(name, min, max) in tables {
        let t = add_table(
            db,
            &manager,
            salle,
            name,
            PartySizes::new(min, max).unwrap(),
        )
        .await
        .unwrap();
        ids.insert(name, t.id);
    }
    if ids.contains_key("T3") && ids.contains_key("T4") {
        add_combination(
            db,
            &manager,
            "T3+T4",
            &[ids["T3"], ids["T4"]],
            PartySizes::new(5, 8).unwrap(),
        )
        .await
        .unwrap();
    }
    let dinner = Seating::new(
        Translated::of([("fr", "Dîner")]),
        time(19, 0, 0, 0),
        Some(time(21, 30, 0, 0)),
        time(23, 0, 0, 0),
    )
    .unwrap();
    for day in [
        Weekday::Monday,
        Weekday::Tuesday,
        Weekday::Wednesday,
        Weekday::Thursday,
        Weekday::Friday,
        Weekday::Saturday,
        Weekday::Sunday,
    ] {
        set_weekly_seatings(db, &manager, day, vec![dinner.clone()])
            .await
            .unwrap();
    }
    Restaurant {
        manager,
        staff: member(Role::Staff),
        public: Actor {
            restaurant: r.id,
            who: Who::Public,
        },
        tables: ids,
    }
}

const SALLE: &[(&str, i32, i32)] = &[("T1", 1, 2), ("T2", 1, 2), ("T3", 2, 4), ("T4", 2, 4)];

/// Sunday 10 January 2027, 10:00 in Brussels.
fn now() -> Timestamp {
    "2027-01-10T09:00:00Z".parse().unwrap()
}

/// Friday 15 January 2027.
const FRIDAY: Date = date(2027, 1, 15);

fn marie() -> Details {
    Details {
        name: "Marie Dubois".into(),
        email: Some("marie@example.be".into()),
        phone: Some("0475 12 34 56".into()),
    }
}

fn online(party_size: i32, arrival: Time, guest: Details) -> NewBooking {
    NewBooking {
        date: FRIDAY,
        arrival,
        party_size,
        requested_area: None,
        guest: Some(guest),
        language: None,
        note: None,
        source: Source::Widget,
    }
}

fn walk_in(party_size: i32, arrival: Time) -> NewBooking {
    NewBooking {
        guest: None,
        ..online(party_size, arrival, Details::default())
    }
}

fn at(h: i8, m: i8) -> Time {
    time(h, m, 0, 0)
}

#[sqlx::test(migrator = "tablr_platform::db::MIGRATOR")]
async fn a_guest_books_and_gets_the_smallest_table(pool: PgPool) {
    let db = Db::from_pool(pool);
    let r = restaurant(&db, SALLE).await;
    let b = create_booking(&db, &r.public, online(2, at(19, 30), marie()), now())
        .await
        .unwrap();
    assert_eq!(b.status, Status::Confirmed);
    assert_eq!(b.tables, [r.tables["T1"]]);
    assert!(b.guest.is_some());
    assert_eq!(b.expires_at, None);
    assert_eq!(
        b.arrival_at,
        "2027-01-15T18:30:00Z".parse::<Timestamp>().unwrap()
    );
    // The next couple gets the other two-seat Table.
    let jan = Details {
        name: "Jan Peeters".into(),
        email: Some("jan@example.be".into()),
        phone: Some("0486 00 00 01".into()),
    };
    let b = create_booking(&db, &r.public, online(2, at(20, 0), jan), now())
        .await
        .unwrap();
    assert_eq!(b.tables, [r.tables["T2"]]);
}

#[sqlx::test(migrator = "tablr_platform::db::MIGRATOR")]
async fn online_guests_give_a_name_email_and_phone(pool: PgPool) {
    // Q78.
    let db = Db::from_pool(pool);
    let r = restaurant(&db, SALLE).await;
    let no_phone = Details {
        phone: None,
        ..marie()
    };
    for new in [
        online(2, at(19, 0), no_phone),
        walk_in(2, at(19, 0)),
        online(
            2,
            at(19, 0),
            Details {
                phone: Some("call me".into()),
                ..marie()
            },
        ),
    ] {
        assert!(matches!(
            create_booking(&db, &r.public, new, now()).await,
            Err(BookingError::Invalid(_))
        ));
    }
    // Staff: a walk-in needs nothing.
    let b = create_booking(&db, &r.staff, walk_in(2, at(19, 0)), now())
        .await
        .unwrap();
    assert_eq!(b.guest, None);
}

#[sqlx::test(migrator = "tablr_platform::db::MIGRATOR")]
async fn a_guest_is_recognised_by_email_or_phone(pool: PgPool) {
    // Q75: Marie phones first; later she books online with her email.
    let db = Db::from_pool(pool);
    let r = restaurant(&db, SALLE).await;
    let by_phone = Details {
        name: "Mme Dubois".into(),
        email: None,
        phone: Some("0475/12.34.56".into()),
    };
    let first = create_booking(
        &db,
        &r.staff,
        NewBooking {
            date: date(2027, 1, 14),
            ..online(2, at(19, 0), by_phone)
        },
        now(),
    )
    .await
    .unwrap();
    let online_details = Details {
        phone: Some("+32 475 123456".into()),
        ..marie()
    };
    let second = create_booking(&db, &r.public, online(2, at(19, 0), online_details), now())
        .await
        .unwrap();
    assert_eq!(first.guest, second.guest);

    // Her email now belongs to that Guest too, even with another phone.
    let new_phone = Details {
        phone: Some("0499 99 99 99".into()),
        ..marie()
    };
    let third = create_booking(
        &db,
        &r.public,
        NewBooking {
            date: date(2027, 1, 16),
            ..online(2, at(19, 0), new_phone)
        },
        now(),
    )
    .await
    .unwrap();
    assert_eq!(first.guest, third.guest);
}

#[sqlx::test(migrator = "tablr_platform::db::MIGRATOR")]
async fn a_guest_books_a_seating_once_online_but_staff_may_book_more(pool: PgPool) {
    // Q76.
    let db = Db::from_pool(pool);
    let r = restaurant(&db, SALLE).await;
    create_booking(&db, &r.public, online(2, at(19, 0), marie()), now())
        .await
        .unwrap();
    assert!(matches!(
        create_booking(&db, &r.public, online(4, at(20, 0), marie()), now()).await,
        Err(BookingError::AlreadyBooked)
    ));
    // An office lunch split over two Tables, booked by phone under one name.
    for _ in 0..2 {
        create_booking(&db, &r.staff, online(2, at(19, 0), marie()), now())
            .await
            .unwrap();
    }
}

#[sqlx::test(migrator = "tablr_platform::db::MIGRATOR")]
async fn large_parties_wait_for_staff_with_their_tables_held(pool: PgPool) {
    let db = Db::from_pool(pool);
    let r = restaurant(&db, SALLE).await;
    // 8 reaches the Approval Threshold: Pending, T3+T4 held.
    let b = create_booking(&db, &r.public, online(8, at(19, 30), marie()), now())
        .await
        .unwrap();
    assert_eq!(b.status, Status::Pending);
    assert_eq!(b.tables.len(), 2);
    // Declined automatically 24 hours from now, well before the Seating.
    assert_eq!(b.expires_at, Some(now() + SignedDuration::from_hours(24)));
    // The held Tables cannot be booked by anyone else.
    assert!(matches!(
        create_booking(&db, &r.staff, walk_in(5, at(19, 0)), now()).await,
        Err(BookingError::Full)
    ));
    // Staff's own large Bookings need no approval.
    let r2 = restaurant(&db, SALLE).await;
    let b = create_booking(&db, &r2.staff, walk_in(8, at(19, 0)), now())
        .await
        .unwrap();
    assert_eq!(b.status, Status::Confirmed);
}

#[sqlx::test(migrator = "tablr_platform::db::MIGRATOR")]
async fn a_pending_booking_close_to_the_seating_is_answered_two_hours_before(pool: PgPool) {
    let db = Db::from_pool(pool);
    let r = restaurant(&db, SALLE).await;
    // Friday 10:00: the Seating starts at 19:00, so Staff have until 17:00.
    let friday_morning: Timestamp = "2027-01-15T09:00:00Z".parse().unwrap();
    let b = create_booking(
        &db,
        &r.public,
        online(8, at(19, 30), marie()),
        friday_morning,
    )
    .await
    .unwrap();
    assert_eq!(
        b.expires_at,
        Some("2027-01-15T16:00:00Z".parse::<Timestamp>().unwrap())
    );
}

#[sqlx::test(migrator = "tablr_platform::db::MIGRATOR")]
async fn a_party_too_large_for_any_table_is_a_request(pool: PgPool) {
    // Q71: 10 is larger than T3+T4 (8).
    let db = Db::from_pool(pool);
    let r = restaurant(&db, SALLE).await;
    let b = create_booking(&db, &r.public, online(10, at(19, 30), marie()), now())
        .await
        .unwrap();
    assert_eq!((b.status, b.tables.len()), (Status::Pending, 0));
    let b = create_booking(&db, &r.staff, walk_in(10, at(19, 30)), now())
        .await
        .unwrap();
    assert_eq!((b.status, b.tables.len()), (Status::Confirmed, 0));
    // Over the Largest Online Party (20), Guests are asked to call.
    assert!(matches!(
        create_booking(&db, &r.public, online(21, at(19, 30), marie()), now()).await,
        Err(BookingError::Refused(_))
    ));
}

#[sqlx::test(migrator = "tablr_platform::db::MIGRATOR")]
async fn an_ai_assistant_booking_holds_its_tables_until_confirmed(pool: PgPool) {
    let db = Db::from_pool(pool);
    let r = restaurant(&db, SALLE).await;
    let b = create_booking(
        &db,
        &r.public,
        NewBooking {
            source: Source::AiAssistant,
            ..online(2, at(19, 0), marie())
        },
        now(),
    )
    .await
    .unwrap();
    assert_eq!(b.status, Status::Unverified);
    assert_eq!(b.tables, [r.tables["T1"]]);
    assert_eq!(b.expires_at, Some(now() + SignedDuration::from_mins(15)));
}

#[sqlx::test(migrator = "tablr_platform::db::MIGRATOR")]
async fn a_full_seating_refuses_and_other_seatings_stay_open(pool: PgPool) {
    let db = Db::from_pool(pool);
    let r = restaurant(&db, SALLE).await;
    for _ in 0..4 {
        create_booking(&db, &r.staff, walk_in(2, at(19, 0)), now())
            .await
            .unwrap();
    }
    assert!(matches!(
        create_booking(&db, &r.staff, walk_in(2, at(19, 0)), now()).await,
        Err(BookingError::Full)
    ));
    // Saturday is untouched.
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
}

#[sqlx::test(migrator = "tablr_platform::db::MIGRATOR")]
async fn guests_choose_an_offered_arrival_time_staff_any_time_in_the_seating(pool: PgPool) {
    let db = Db::from_pool(pool);
    let r = restaurant(&db, SALLE).await;
    for arrival in [at(19, 7), at(22, 0), at(18, 45)] {
        assert!(matches!(
            create_booking(&db, &r.public, online(2, arrival, marie()), now()).await,
            Err(BookingError::NoSuchArrival)
        ));
    }
    for arrival in [at(19, 7), at(22, 30)] {
        create_booking(&db, &r.staff, walk_in(2, arrival), now())
            .await
            .unwrap();
    }
    assert!(matches!(
        create_booking(&db, &r.staff, walk_in(2, at(23, 0)), now()).await,
        Err(BookingError::NoSuchArrival)
    ));
}

#[sqlx::test(migrator = "tablr_platform::db::MIGRATOR")]
async fn many_simultaneous_bookings_for_the_last_table_produce_exactly_one(pool: PgPool) {
    let db = Db::from_pool(pool);
    let r = restaurant(&db, &[("T1", 1, 2)]).await;
    let attempts: Vec<_> = (0..20)
        .map(|_| {
            let (db, staff) = (db.clone(), r.staff);
            tokio::spawn(
                async move { create_booking(&db, &staff, walk_in(2, at(19, 0)), now()).await },
            )
        })
        .collect();
    let mut won = 0;
    for attempt in attempts {
        match attempt.await.unwrap() {
            Ok(_) => won += 1,
            Err(BookingError::Full) => {}
            Err(other) => panic!("unexpected {other:?}"),
        }
    }
    assert_eq!(won, 1);
}

#[sqlx::test(migrator = "tablr_platform::db::MIGRATOR")]
async fn the_database_itself_refuses_two_holds_on_one_table(pool: PgPool) {
    // The last line of defence, without the engine or the lock.
    let db = Db::from_pool(pool);
    let r = restaurant(&db, SALLE).await;
    let b = create_booking(&db, &r.staff, walk_in(2, at(19, 0)), now())
        .await
        .unwrap();
    let mut tx = db.begin(&r.manager).await.unwrap();
    let err = sqlx::query(
        "INSERT INTO booking_holds (restaurant_id, booking_id, table_id, hold_period)
         SELECT restaurant_id, id, $2, tstzrange(seating_starts + interval '1 hour', seating_ends)
         FROM bookings WHERE id = $1",
    )
    .bind(b.id)
    .bind(r.tables["T2"])
    .execute(&mut *tx)
    .await;
    assert!(err.is_ok(), "another Table is fine");
    let err = sqlx::query(
        "INSERT INTO bookings (id, restaurant_id, seating_date, seating_starts, seating_ends,
            arrival_at, party_size, status, channel, language)
         SELECT $2, restaurant_id, seating_date, seating_starts, seating_ends, arrival_at,
            2, 'confirmed', 'staff', 'fr' FROM bookings WHERE id = $1;",
    )
    .bind(b.id)
    .bind(uuid::Uuid::now_v7())
    .execute(&mut *tx)
    .await;
    assert!(err.is_ok());
    let err = sqlx::query(
        "INSERT INTO booking_holds (restaurant_id, booking_id, table_id, hold_period)
         SELECT b.restaurant_id, b.id, $1, tstzrange(b.seating_starts, b.seating_ends)
         FROM bookings b WHERE b.id <> $2",
    )
    .bind(r.tables["T1"])
    .bind(b.id)
    .execute(&mut *tx)
    .await
    .unwrap_err();
    let db_err = err.as_database_error().unwrap();
    assert_eq!(db_err.code().as_deref(), Some("23P01"));
    assert_eq!(
        db_err.constraint(),
        Some("booking_holds_table_id_hold_period_excl")
    );
}

#[sqlx::test(migrator = "tablr_platform::db::MIGRATOR")]
async fn one_restaurants_bookings_and_guests_never_reach_another(pool: PgPool) {
    let db = Db::from_pool(pool);
    let chez_marie = restaurant(&db, SALLE).await;
    let jan = restaurant(&db, SALLE).await;
    create_booking(
        &db,
        &chez_marie.public,
        online(2, at(19, 0), marie()),
        now(),
    )
    .await
    .unwrap();
    // The same person at another Restaurant is that Restaurant's own Guest,
    // and gets that Restaurant's T1.
    let b = create_booking(&db, &jan.public, online(2, at(19, 0), marie()), now())
        .await
        .unwrap();
    assert_eq!(b.tables, [jan.tables["T1"]]);
    let mut tx = db.begin(&jan.staff).await.unwrap();
    let (bookings, guests): (i64, i64) =
        sqlx::query_as("SELECT (SELECT count(*) FROM bookings), (SELECT count(*) FROM guests)")
            .fetch_one(&mut *tx)
            .await
            .unwrap();
    assert_eq!((bookings, guests), (1, 1));
    tx.commit().await.unwrap();
    assert!(unisolated_tables(&db).await.unwrap().is_empty());
}
