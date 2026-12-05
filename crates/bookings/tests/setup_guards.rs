//! Setup changes that would affect upcoming Bookings are refused; Staff can
//! cancel a whole Seating first. Through the database.

mod common;

use common::*;
use jiff::{
    Timestamp,
    civil::{Weekday, date, time},
};
use sqlx::PgPool;
use tablr_bookings::{
    NewBooking, Status, create_booking,
    lifecycle::{booking, cancel_seating},
};
use tablr_platform::db::{Db, unisolated_tables};
use tablr_restaurants::{
    SetupError,
    layout::{
        PartySizes, add_table, layout, remove_combination, remove_table, set_table_party_sizes,
    },
    schedule::{Seating, add_exception, remove_exception, set_weekly_seatings},
    text::Translated,
};

fn affected(result: Result<impl std::fmt::Debug, SetupError>) -> Vec<uuid::Uuid> {
    match result {
        Err(SetupError::AffectsBookings(found)) => found.into_iter().map(|b| b.id).collect(),
        other => panic!("expected AffectsBookings, got {other:?}"),
    }
}

fn dinner(fr: &str, starts: (i8, i8), ends: (i8, i8)) -> Seating {
    Seating::new(
        Translated::of([("fr", fr)]),
        time(starts.0, starts.1, 0, 0),
        None,
        time(ends.0, ends.1, 0, 0),
    )
    .unwrap()
}

#[sqlx::test(migrator = "tablr_platform::db::MIGRATOR")]
async fn a_booked_table_cannot_be_removed_others_can(pool: PgPool) {
    let db = Db::from_pool(pool);
    let r = restaurant(&db, SALLE).await;
    let b = create_booking(&db, &r.public, online(2, at(19, 0), marie()), now())
        .await
        .unwrap();
    assert_eq!(
        affected(remove_table(&db, &r.manager, r.tables["T1"]).await),
        [b.id.0]
    );
    remove_table(&db, &r.manager, r.tables["T2"]).await.unwrap();
    let l = layout(&db, &r.manager).await.unwrap();
    assert!(!l.tables.iter().any(|t| t.name == "T2"));
    // The name can be used again.
    let salle = l.areas[0].id;
    add_table(&db, &r.manager, salle, "T2", PartySizes::new(1, 2).unwrap())
        .await
        .unwrap();
}

#[sqlx::test(migrator = "tablr_platform::db::MIGRATOR")]
async fn a_combination_in_use_keeps_itself_and_its_tables(pool: PgPool) {
    let db = Db::from_pool(pool);
    let r = restaurant(&db, SALLE).await;
    let b = create_booking(&db, &r.public, online(6, at(19, 0), marie()), now())
        .await
        .unwrap();
    let combination = b.combination.unwrap();
    assert_eq!(
        affected(remove_combination(&db, &r.manager, combination).await),
        [b.id.0]
    );
    assert_eq!(
        affected(remove_table(&db, &r.manager, r.tables["T4"]).await),
        [b.id.0]
    );
}

#[sqlx::test(migrator = "tablr_platform::db::MIGRATOR")]
async fn removing_a_table_removes_its_combinations(pool: PgPool) {
    let db = Db::from_pool(pool);
    let r = restaurant(&db, SALLE).await;
    remove_table(&db, &r.manager, r.tables["T3"]).await.unwrap();
    assert!(
        layout(&db, &r.manager)
            .await
            .unwrap()
            .combinations
            .is_empty()
    );
}

#[sqlx::test(migrator = "tablr_platform::db::MIGRATOR")]
async fn a_table_cannot_shrink_below_the_party_booked_on_it(pool: PgPool) {
    let db = Db::from_pool(pool);
    let r = restaurant(&db, SALLE).await;
    let b = create_booking(&db, &r.public, online(2, at(19, 0), marie()), now())
        .await
        .unwrap();
    let t1 = r.tables["T1"];
    assert_eq!(
        affected(set_table_party_sizes(&db, &r.manager, t1, PartySizes::new(1, 1).unwrap()).await),
        [b.id.0]
    );
    set_table_party_sizes(&db, &r.manager, t1, PartySizes::new(1, 4).unwrap())
        .await
        .unwrap();
}

#[sqlx::test(migrator = "tablr_platform::db::MIGRATOR")]
async fn a_booked_seating_cannot_move_but_may_be_renamed(pool: PgPool) {
    let db = Db::from_pool(pool);
    let r = restaurant(&db, SALLE).await;
    let b = create_booking(&db, &r.public, online(2, at(19, 0), marie()), now())
        .await
        .unwrap();
    // Friday dinner starting at 19:30 instead of 19:00.
    let later = dinner("Dîner", (19, 30), (23, 0));
    assert_eq!(
        affected(set_weekly_seatings(&db, &r.manager, Weekday::Friday, vec![later.clone()]).await),
        [b.id.0]
    );
    // Same times under a new name, or another weekday, are fine.
    set_weekly_seatings(
        &db,
        &r.manager,
        Weekday::Friday,
        vec![dinner("Souper", (19, 0), (23, 0))],
    )
    .await
    .unwrap();
    set_weekly_seatings(&db, &r.manager, Weekday::Monday, vec![later])
        .await
        .unwrap();
}

#[sqlx::test(migrator = "tablr_platform::db::MIGRATOR")]
async fn a_booked_day_cannot_be_closed_until_its_seating_is_cancelled(pool: PgPool) {
    let db = Db::from_pool(pool);
    let r = restaurant(&db, SALLE).await;
    let a = create_booking(&db, &r.public, online(2, at(19, 0), marie()), now())
        .await
        .unwrap();
    let b = create_booking(&db, &r.staff, walk_in(4, at(20, 0)), now())
        .await
        .unwrap();
    let friday = date(2027, 1, 15);
    let mut refused = affected(add_exception(&db, &r.staff, friday, friday, vec![], None).await);
    refused.sort();
    let mut expected = vec![a.id.0, b.id.0];
    expected.sort();
    assert_eq!(refused, expected);
    // A special Seating with the same times keeps the Bookings: allowed.
    let same_times = vec![dinner("Dîner de gala", (19, 0), (23, 0))];
    let gala = add_exception(&db, &r.staff, friday, friday, same_times, None)
        .await
        .unwrap();
    remove_exception(&db, &r.staff, gala).await.unwrap();

    // Cancel the Seating, then close the day.
    let mut cancelled = cancel_seating(&db, &r.staff, friday, a.seating.starts, now())
        .await
        .unwrap();
    cancelled.sort();
    let mut ids = vec![a.id, b.id];
    ids.sort();
    assert_eq!(cancelled, ids);
    assert_eq!(
        booking(&db, &r.staff, a.id).await.unwrap().status,
        Status::Cancelled
    );
    add_exception(&db, &r.staff, friday, friday, vec![], Some("Fermé"))
        .await
        .unwrap();
}

#[sqlx::test(migrator = "tablr_platform::db::MIGRATOR")]
async fn bookings_made_for_an_exception_keep_it(pool: PgPool) {
    let db = Db::from_pool(pool);
    let r = restaurant(&db, SALLE).await;
    let friday = date(2027, 1, 15);
    let early = add_exception(
        &db,
        &r.staff,
        friday,
        friday,
        vec![dinner("Dîner tôt", (18, 0), (22, 0))],
        None,
    )
    .await
    .unwrap();
    let b = create_booking(&db, &r.public, online(2, at(18, 0), marie()), now())
        .await
        .unwrap();
    assert_eq!(
        affected(remove_exception(&db, &r.staff, early).await),
        [b.id.0]
    );
}

#[sqlx::test(migrator = "tablr_platform::db::MIGRATOR")]
async fn past_bookings_do_not_block_setup(pool: PgPool) {
    let db = Db::from_pool(pool);
    let r = restaurant(&db, SALLE).await;
    // Staff record a Booking from last January, before today.
    let past = NewBooking {
        date: date(2026, 1, 9),
        ..walk_in(2, at(19, 0))
    };
    let long_ago: Timestamp = "2026-01-01T12:00:00Z".parse().unwrap();
    create_booking(&db, &r.staff, past, long_ago).await.unwrap();
    remove_table(&db, &r.manager, r.tables["T1"]).await.unwrap();
    assert!(unisolated_tables(&db).await.unwrap().is_empty());
}
