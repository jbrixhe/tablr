//! What the Agency does with Bookings, and whole Seatings cancelled, go to the
//! Audit Log; everyday Booking work does not.

mod common;

use common::*;
use sqlx::PgPool;
use tablr_bookings::{
    create_booking,
    lifecycle::{cancel, cancel_seating},
};
use tablr_platform::{
    actor::{Actor, PersonId, Who},
    db::Db,
};

async fn actions(db: &Db, as_: &Actor) -> Vec<String> {
    let mut tx = db.begin(as_).await.unwrap();
    sqlx::query_scalar("SELECT action FROM audit_log WHERE action LIKE 'booking.%' OR action LIKE 'seating.%' ORDER BY at, id")
        .fetch_all(&mut *tx)
        .await
        .unwrap()
}

#[sqlx::test(migrator = "tablr_platform::db::MIGRATOR")]
async fn the_agency_s_booking_work_is_recorded_the_staff_s_is_not(pool: PgPool) {
    let db = Db::from_pool(pool);
    let r = restaurant(&db, SALLE).await;
    let agency = Actor {
        restaurant: r.manager.restaurant,
        who: Who::Agency {
            person: PersonId::new(),
        },
        confirmed: false,
    };
    let by_staff = create_booking(&db, &r.staff, walk_in(2, at(19, 0)), now())
        .await
        .unwrap();
    cancel(&db, &r.staff, by_staff.id, now()).await.unwrap();
    assert!(actions(&db, &r.manager).await.is_empty());

    let by_agency = create_booking(&db, &agency, walk_in(2, at(19, 0)), now())
        .await
        .unwrap();
    cancel(&db, &agency, by_agency.id, now()).await.unwrap();
    assert_eq!(
        actions(&db, &r.manager).await,
        ["booking.created", "booking.cancelled"]
    );
}

#[sqlx::test(migrator = "tablr_platform::db::MIGRATOR")]
async fn cancelling_a_whole_seating_is_recorded(pool: PgPool) {
    let db = Db::from_pool(pool);
    let r = restaurant(&db, SALLE).await;
    let b = create_booking(&db, &r.public, online(2, at(19, 0), marie()), now())
        .await
        .unwrap();
    cancel_seating(&db, &r.staff, FRIDAY, b.seating.starts, now())
        .await
        .unwrap();
    assert_eq!(actions(&db, &r.manager).await, ["seating.cancelled"]);
}
