//! Booking rules, through the database.

use sqlx::PgPool;
use tablr_platform::{
    actor::{Actor, PersonId, Privileged, Role, Who},
    db::Db,
};
use tablr_restaurants::{
    SetupError,
    layout::{NewRestaurant, create_restaurant},
    rules::{BookingRules, booking_rules, set_booking_rules},
};

const AGENCY: Privileged = Privileged::Agency {
    person: PersonId(uuid::Uuid::nil()),
};

async fn restaurant(db: &Db) -> (Actor, Actor) {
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
        confirmed: true,
    };
    (member(Role::Manager), member(Role::Staff))
}

#[sqlx::test(migrator = "tablr_platform::db::MIGRATOR")]
async fn a_new_restaurant_has_the_default_rules(pool: PgPool) {
    let db = Db::from_pool(pool);
    let (_, staff) = restaurant(&db).await;
    assert_eq!(
        booking_rules(&db, &staff).await.unwrap(),
        BookingRules::default()
    );
}

#[sqlx::test(migrator = "tablr_platform::db::MIGRATOR")]
async fn a_manager_changes_the_rules_of_their_restaurant_only(pool: PgPool) {
    let db = Db::from_pool(pool);
    let (marie, _) = restaurant(&db).await;
    let (jan, _) = restaurant(&db).await;
    let rules = BookingRules {
        booking_window_days: 60,
        minimum_notice_minutes: 120,
        approval_threshold: None,
        change_cutoff_minutes: Some(24 * 60),
        arrival_interval_minutes: 30,
        largest_online_party: 12,
    };
    set_booking_rules(&db, &marie, rules).await.unwrap();

    assert_eq!(booking_rules(&db, &marie).await.unwrap(), rules);
    assert_eq!(
        booking_rules(&db, &jan).await.unwrap(),
        BookingRules::default()
    );
}

#[sqlx::test(migrator = "tablr_platform::db::MIGRATOR")]
async fn staff_cannot_change_the_rules(pool: PgPool) {
    let db = Db::from_pool(pool);
    let (_, staff) = restaurant(&db).await;
    assert!(matches!(
        set_booking_rules(&db, &staff, BookingRules::default()).await,
        Err(SetupError::Forbidden)
    ));
}

#[sqlx::test(migrator = "tablr_platform::db::MIGRATOR")]
async fn invalid_rules_are_refused_before_reaching_the_database(pool: PgPool) {
    let db = Db::from_pool(pool);
    let (manager, _) = restaurant(&db).await;
    let rules = BookingRules {
        arrival_interval_minutes: 7,
        ..BookingRules::default()
    };
    assert!(matches!(
        set_booking_rules(&db, &manager, rules).await,
        Err(SetupError::Invalid(_))
    ));
}
