//! Paired Devices, through the database.

use jiff::{SignedDuration, Timestamp};
use sqlx::PgPool;
use tablr_identity::{
    IdentityError,
    audit::{By, audit_log},
    devices::{authenticate, complete_pairing, devices, revoke, start_pairing},
};
use tablr_platform::{
    actor::{Actor, PersonId, Privileged, RestaurantId, Role, Who},
    db::Db,
};
use tablr_restaurants::layout::{NewRestaurant, create_restaurant};

fn at(s: &str) -> Timestamp {
    s.parse().unwrap()
}

async fn restaurant(db: &Db, name: &str) -> RestaurantId {
    create_restaurant(
        db,
        &Privileged::Agency {
            person: PersonId::new(),
        },
        NewRestaurant {
            name: name.into(),
            time_zone: None,
            languages: None,
        },
    )
    .await
    .unwrap()
    .id
}

fn manager(restaurant: RestaurantId) -> Actor {
    Actor {
        restaurant,
        who: Who::Member {
            person: PersonId::new(),
            role: Role::Manager,
        },
        confirmed: true,
    }
}

#[sqlx::test(migrator = "tablr_platform::db::MIGRATOR")]
async fn a_manager_pairs_a_tablet_which_acts_as_staff_until_revoked(pool: PgPool) {
    let db = Db::from_pool(pool);
    let r = restaurant(&db, "Chez Marie").await;
    let marie = manager(r);
    let t0 = at("2027-01-10T09:00:00Z");
    let code = start_pairing(&db, &marie, "Tablette accueil", t0)
        .await
        .unwrap();
    assert_eq!(code.expires_at, t0 + SignedDuration::from_mins(10));

    // Typed on the tablet, in lower case with spaces.
    let typed = code.code.to_lowercase().replace('-', " ");
    let paired = complete_pairing(&db, &typed, t0 + SignedDuration::from_mins(3))
        .await
        .unwrap();
    assert_eq!(paired.name, "Tablette accueil");
    assert_eq!(paired.actor.restaurant, r);
    assert!(paired.actor.is_staff() && !paired.actor.is_manager());

    // The code works once.
    assert!(matches!(
        complete_pairing(&db, &code.code, t0 + SignedDuration::from_mins(4)).await,
        Err(IdentityError::NotFound(_))
    ));

    let later = t0 + SignedDuration::from_hours(5);
    let device = authenticate(&db, &paired.token, later)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(device, paired.actor);
    let list = devices(&db, &marie).await.unwrap();
    assert_eq!(list.len(), 1);
    assert_eq!(list[0].last_seen_at, later);

    revoke(&db, &marie, list[0].id, later).await.unwrap();
    assert!(
        authenticate(&db, &paired.token, later)
            .await
            .unwrap()
            .is_none()
    );
    assert_eq!(
        devices(&db, &marie).await.unwrap()[0].revoked_at,
        Some(later)
    );

    let log = audit_log(&db, &marie, None, 10).await.unwrap();
    let steps: Vec<&str> = log.iter().rev().map(|e| e.action.as_str()).collect();
    assert_eq!(
        steps,
        ["device.pairing_started", "device.paired", "device.revoked"]
    );
    assert!(matches!(log[1].by, By::PairedDevice { .. }));
}

#[sqlx::test(migrator = "tablr_platform::db::MIGRATOR")]
async fn a_code_expires_and_an_idle_device_is_forgotten(pool: PgPool) {
    let db = Db::from_pool(pool);
    let r = restaurant(&db, "Chez Marie").await;
    let t0 = at("2027-01-10T09:00:00Z");
    let late = start_pairing(&db, &manager(r), "Bar", t0).await.unwrap();
    assert!(
        complete_pairing(&db, &late.code, t0 + SignedDuration::from_mins(10))
            .await
            .is_err()
    );
    let code = start_pairing(&db, &manager(r), "Bar", t0).await.unwrap();
    let paired = complete_pairing(&db, &code.code, t0).await.unwrap();
    let day = SignedDuration::from_hours(24);
    assert!(
        authenticate(&db, &paired.token, t0 + day * 89)
            .await
            .unwrap()
            .is_some()
    );
    // Used on day 89: good until day 179.
    assert!(
        authenticate(&db, &paired.token, t0 + day * 178)
            .await
            .unwrap()
            .is_some()
    );
    assert!(
        authenticate(&db, &paired.token, t0 + day * 269)
            .await
            .unwrap()
            .is_none()
    );
}

#[sqlx::test(migrator = "tablr_platform::db::MIGRATOR")]
async fn only_a_confirmed_manager_pairs_or_revokes(pool: PgPool) {
    let db = Db::from_pool(pool);
    let r = restaurant(&db, "Chez Marie").await;
    let t0 = at("2027-01-10T09:00:00Z");
    let staff = Actor {
        who: Who::Member {
            person: PersonId::new(),
            role: Role::Staff,
        },
        ..manager(r)
    };
    let unconfirmed = Actor {
        confirmed: false,
        ..manager(r)
    };
    assert!(matches!(
        start_pairing(&db, &staff, "Bar", t0).await,
        Err(IdentityError::Forbidden)
    ));
    assert!(matches!(
        start_pairing(&db, &unconfirmed, "Bar", t0).await,
        Err(IdentityError::NeedsConfirmation)
    ));
    let code = start_pairing(&db, &manager(r), "Bar", t0).await.unwrap();
    let device = complete_pairing(&db, &code.code, t0).await.unwrap().actor;
    // A tablet cannot pair other tablets.
    assert!(matches!(
        start_pairing(&db, &device, "Another", t0).await,
        Err(IdentityError::Forbidden)
    ));
    let Who::PairedDevice(id) = device.who else {
        panic!()
    };
    assert!(matches!(
        revoke(&db, &unconfirmed, id, t0).await,
        Err(IdentityError::NeedsConfirmation)
    ));
}

#[sqlx::test(migrator = "tablr_platform::db::MIGRATOR")]
async fn a_restaurant_sees_and_revokes_only_its_own_devices(pool: PgPool) {
    let db = Db::from_pool(pool);
    let a = restaurant(&db, "Chez Marie").await;
    let b = restaurant(&db, "Le Bistrot").await;
    let t0 = at("2027-01-10T09:00:00Z");
    let code = start_pairing(&db, &manager(a), "Accueil", t0)
        .await
        .unwrap();
    let device = complete_pairing(&db, &code.code, t0).await.unwrap().actor;
    let Who::PairedDevice(id) = device.who else {
        panic!()
    };
    assert!(devices(&db, &manager(b)).await.unwrap().is_empty());
    assert!(matches!(
        revoke(&db, &manager(b), id, t0).await,
        Err(IdentityError::NotFound(_))
    ));
}
