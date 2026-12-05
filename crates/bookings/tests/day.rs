//! The Staff app's day view, and moving a Booking to other Tables.

mod common;

use common::*;
use sqlx::PgPool;
use tablr_bookings::{
    BookingError, create_booking,
    day::bookings_on,
    lifecycle::{cancel, move_tables},
};
use tablr_platform::db::Db;

#[sqlx::test(migrator = "tablr_platform::db::MIGRATOR")]
async fn staff_see_the_whole_day_in_order(pool: PgPool) {
    let db = Db::from_pool(pool);
    let r = restaurant(&db, SALLE).await;
    let late = create_booking(&db, &r.public, online(2, at(20, 30), marie()), now())
        .await
        .unwrap();
    let walk_in = create_booking(&db, &r.staff, walk_in(3, at(19, 0)), now())
        .await
        .unwrap();
    let mut other = online(2, at(19, 30), marie());
    other.guest.as_mut().unwrap().email = Some("jan@example.be".into());
    other.guest.as_mut().unwrap().phone = Some("0476 11 22 33".into());
    other.guest.as_mut().unwrap().name = "Jan Peeters".into();
    other.note = Some("Allergie aux noix".into());
    let cancelled = create_booking(&db, &r.public, other, now()).await.unwrap();
    cancel(&db, &r.staff, cancelled.id, now()).await.unwrap();

    let day = bookings_on(&db, &r.staff, FRIDAY).await.unwrap();
    let seen: Vec<_> = day
        .iter()
        .map(|d| (d.booking.id, d.name.as_deref(), d.channel.as_str()))
        .collect();
    assert_eq!(
        seen,
        [
            (walk_in.id, None, "staff"),
            (cancelled.id, Some("Jan Peeters"), "online"),
            (late.id, Some("Marie Dubois"), "online"),
        ]
    );
    assert_eq!(day[1].note.as_deref(), Some("Allergie aux noix"));
    assert_eq!(day[2].phone.as_deref(), Some("+32475123456"));
    assert!(
        bookings_on(&db, &r.staff, FRIDAY.tomorrow().unwrap())
            .await
            .unwrap()
            .is_empty()
    );

    assert!(matches!(
        bookings_on(&db, &r.public, FRIDAY).await,
        Err(BookingError::Forbidden)
    ));
    // Another Restaurant's Staff see nothing of it.
    let other = restaurant(&db, SALLE).await;
    assert!(
        bookings_on(&db, &other.staff, FRIDAY)
            .await
            .unwrap()
            .is_empty()
    );
}

#[sqlx::test(migrator = "tablr_platform::db::MIGRATOR")]
async fn staff_move_a_booking_to_free_tables_that_seat_it(pool: PgPool) {
    let db = Db::from_pool(pool.clone());
    let r = restaurant(&db, SALLE).await;
    let b = create_booking(&db, &r.public, online(2, at(19, 30), marie()), now())
        .await
        .unwrap();
    assert_eq!(b.tables, [r.tables["T1"]]);
    let other = create_booking(&db, &r.staff, walk_in(2, at(19, 0)), now())
        .await
        .unwrap();
    assert_eq!(other.tables, [r.tables["T2"]]);

    // T2 is taken; T3 is free.
    assert!(matches!(
        move_tables(&db, &r.staff, b.id, vec![r.tables["T2"]], now()).await,
        Err(BookingError::TablesTaken)
    ));
    let moved = move_tables(&db, &r.staff, b.id, vec![r.tables["T3"]], now())
        .await
        .unwrap();
    assert_eq!(moved.tables, [r.tables["T3"]]);
    assert_eq!(moved.combination, None);

    // T1 is free again for someone else.
    let next = create_booking(&db, &r.staff, walk_in(2, at(19, 15)), now())
        .await
        .unwrap();
    assert_eq!(next.tables, [r.tables["T1"]]);

    // Tables too small for the party are refused, and so are the public.
    let four = create_booking(&db, &r.staff, walk_in(4, at(19, 0)), now())
        .await
        .unwrap();
    assert!(matches!(
        move_tables(&db, &r.staff, four.id, vec![r.tables["T2"]], now()).await,
        Err(BookingError::Invalid(_))
    ));
    assert!(matches!(
        move_tables(&db, &r.public, b.id, vec![r.tables["T4"]], now()).await,
        Err(BookingError::Forbidden)
    ));

    // Where a Guest sits is the Restaurant's business: nothing is emailed.
    let events: i64 =
        sqlx::query_scalar("SELECT count(*) FROM booking_events WHERE kind <> 'created'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(events, 0);
}

#[sqlx::test(migrator = "tablr_platform::db::MIGRATOR")]
async fn staff_see_the_name_given_for_each_booking(pool: PgPool) {
    let db = Db::from_pool(pool);
    let r = restaurant(&db, SALLE).await;
    let first = create_booking(&db, &r.public, online(2, at(19, 0), marie()), now())
        .await
        .unwrap();
    // (One active Booking per Guest and Seating.)
    cancel(&db, &r.staff, first.id, now()).await.unwrap();
    // Marie's phone number, another name: the same Guest to Tablr, but the
    // restaurant expects Léa.
    let mut lea = online(2, at(20, 0), marie());
    let details = lea.guest.as_mut().unwrap();
    details.name = "Léa Vermeulen".into();
    details.email = Some("lea@example.be".into());
    let b = create_booking(&db, &r.public, lea, now()).await.unwrap();

    let day = bookings_on(&db, &r.staff, FRIDAY).await.unwrap();
    let seen = day.iter().find(|d| d.booking.id == b.id).unwrap();
    assert_eq!(seen.name.as_deref(), Some("Léa Vermeulen"));
    assert_eq!(seen.email.as_deref(), Some("lea@example.be"));
    assert_eq!(seen.phone.as_deref(), Some("+32475123456"));
    assert_eq!(
        day.iter().map(|d| d.name.as_deref()).collect::<Vec<_>>(),
        [Some("Marie Dubois"), Some("Léa Vermeulen")]
    );
}
