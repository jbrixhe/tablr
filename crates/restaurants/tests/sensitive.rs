//! Setup changes are Sensitive Actions, and all go to the Audit Log.

use jiff::civil::{Weekday, date, time};
use sqlx::PgPool;
use tablr_platform::{
    actor::{Actor, PersonId, Privileged, Role, Who},
    db::Db,
};
use tablr_restaurants::{
    SetupError,
    layout::{NewRestaurant, PartySizes, add_area, add_table, create_restaurant, remove_table},
    profile::{Profile, set_profile},
    rules::{BookingRules, set_booking_rules},
    schedule::{Seating, add_exception, set_weekly_seatings},
    text::Translated,
};

async fn restaurant(db: &Db) -> (Actor, Actor, Actor) {
    let r = create_restaurant(
        db,
        &Privileged::Agency {
            person: PersonId::new(),
        },
        NewRestaurant {
            name: "Chez Marie".into(),
            time_zone: None,
            languages: None,
        },
    )
    .await
    .unwrap();
    let member = |role, confirmed| Actor {
        restaurant: r.id,
        who: Who::Member {
            person: PersonId::new(),
            role,
        },
        confirmed,
    };
    (
        member(Role::Manager, true),
        member(Role::Manager, false),
        member(Role::Staff, false),
    )
}

fn needs_confirmation<T: std::fmt::Debug>(r: Result<T, SetupError>) {
    assert!(matches!(r, Err(SetupError::NeedsConfirmation)), "{r:?}");
}

fn dinner() -> Seating {
    Seating::new(
        Translated::of([("fr", "Dîner")]),
        time(19, 0, 0, 0),
        None,
        time(23, 0, 0, 0),
    )
    .unwrap()
}

#[sqlx::test(migrator = "tablr_platform::db::MIGRATOR")]
async fn a_manager_confirms_who_they_are_before_changing_the_setup(pool: PgPool) {
    let db = Db::from_pool(pool);
    let (confirmed, unconfirmed, staff) = restaurant(&db).await;
    let salle = add_area(&db, &confirmed, Translated::of([("fr", "Salle")]))
        .await
        .unwrap()
        .id;
    let t1 = add_table(&db, &confirmed, salle, "T1", PartySizes::new(1, 2).unwrap())
        .await
        .unwrap()
        .id;

    needs_confirmation(add_area(&db, &unconfirmed, Translated::of([("fr", "Bar")])).await);
    needs_confirmation(
        add_table(
            &db,
            &unconfirmed,
            salle,
            "T2",
            PartySizes::new(1, 2).unwrap(),
        )
        .await,
    );
    needs_confirmation(remove_table(&db, &unconfirmed, t1).await);
    needs_confirmation(set_booking_rules(&db, &unconfirmed, BookingRules::default()).await);
    needs_confirmation(set_profile(&db, &unconfirmed, Profile::default()).await);
    needs_confirmation(
        set_weekly_seatings(&db, &unconfirmed, Weekday::Friday, vec![dinner()]).await,
    );
    // Staff remain refused outright, confirmed or not.
    assert!(matches!(
        set_booking_rules(&db, &staff, BookingRules::default()).await,
        Err(SetupError::Forbidden)
    ));
    // Schedule Exceptions are everyday Staff work, not Sensitive Actions.
    let christmas = date(2027, 12, 25);
    add_exception(&db, &staff, christmas, christmas, vec![], Some("Fermé"))
        .await
        .unwrap();
}

#[sqlx::test(migrator = "tablr_platform::db::MIGRATOR")]
async fn every_setup_change_is_in_the_audit_log(pool: PgPool) {
    let db = Db::from_pool(pool);
    let (manager, _, staff) = restaurant(&db).await;
    let salle = add_area(&db, &manager, Translated::of([("fr", "Salle")]))
        .await
        .unwrap()
        .id;
    let t1 = add_table(&db, &manager, salle, "T1", PartySizes::new(1, 2).unwrap())
        .await
        .unwrap()
        .id;
    remove_table(&db, &manager, t1).await.unwrap();
    set_booking_rules(
        &db,
        &manager,
        BookingRules {
            approval_threshold: Some(10),
            ..BookingRules::default()
        },
    )
    .await
    .unwrap();
    set_weekly_seatings(&db, &manager, Weekday::Friday, vec![dinner()])
        .await
        .unwrap();
    let christmas = date(2027, 12, 25);
    add_exception(&db, &staff, christmas, christmas, vec![], None)
        .await
        .unwrap();
    set_profile(&db, &manager, Profile::default())
        .await
        .unwrap();

    let mut tx = db.begin(&manager).await.unwrap();
    let log: Vec<(String, serde_json::Value)> =
        sqlx::query_as("SELECT action, details FROM audit_log ORDER BY at, id")
            .fetch_all(&mut *tx)
            .await
            .unwrap()
            .into_iter()
            .map(|(a, d): (String, sqlx::types::Json<serde_json::Value>)| (a, d.0))
            .collect();
    let actions: Vec<&str> = log.iter().map(|(a, _)| a.as_str()).collect();
    assert_eq!(
        actions,
        [
            "area.added",
            "table.added",
            "table.removed",
            "booking_rules.changed",
            "weekly_schedule.changed",
            "schedule_exception.added",
            "profile.changed"
        ]
    );
    assert_eq!(log[1].1["name"], "T1");
    assert_eq!(log[3].1["approval_threshold"], 10);
    assert_eq!(log[4].1["weekday"], 5);
}
