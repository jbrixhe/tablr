//! The Restaurant Profile, through the database.

use sqlx::PgPool;
use tablr_platform::{
    actor::{Actor, PersonId, Privileged, Role, Who},
    db::{Db, unisolated_tables},
};
use tablr_restaurants::{
    SetupError,
    layout::{NewRestaurant, create_restaurant},
    profile::{Address, Location, Profile, profile, set_profile},
    text::Translated,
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

fn chez_marie() -> Profile {
    Profile {
        cuisines: vec!["belgian".into(), "brasserie".into()],
        features: vec!["terrace".into(), "kids_menu".into()],
        price_range: Some(2),
        speciality: Translated::of([
            ("fr", "Moules-frites toute l'année"),
            ("en", "Mussels and fries all year round"),
        ]),
        description: Translated::of([("fr", "Une brasserie de quartier.")]),
        address: Some(Address {
            street: "Rue du Bailli 1".into(),
            postcode: "1050".into(),
            city: "Ixelles".into(),
            country: "BE".into(),
        }),
        location: Some(Location {
            latitude: 50.8275,
            longitude: 4.3725,
        }),
        phone: Some("+32 2 123 45 67".into()),
        email: None,
        website: Some("https://chez-marie.example".into()),
        listed: true,
        booking_note: Translated::of([("fr", "Terrasse selon la météo")]),
        confirmation_note: Translated::default(),
        cancellation_policy: Translated::of([("fr", "Merci de prévenir 24 h à l'avance.")]),
    }
}

#[sqlx::test(migrator = "tablr_platform::db::MIGRATOR")]
async fn a_new_restaurant_has_an_empty_listed_profile(pool: PgPool) {
    let db = Db::from_pool(pool);
    let (_, staff) = restaurant(&db).await;
    let p = profile(&db, &staff).await.unwrap();
    assert_eq!(p, Profile::default());
    assert!(p.listed);
}

#[sqlx::test(migrator = "tablr_platform::db::MIGRATOR")]
async fn a_manager_saves_and_changes_the_profile(pool: PgPool) {
    let db = Db::from_pool(pool);
    let (manager, staff) = restaurant(&db).await;
    set_profile(&db, &manager, chez_marie()).await.unwrap();
    assert_eq!(profile(&db, &staff).await.unwrap(), chez_marie());

    let opted_out = Profile {
        listed: false,
        address: None,
        location: None,
        ..chez_marie()
    };
    set_profile(&db, &manager, opted_out.clone()).await.unwrap();
    assert_eq!(profile(&db, &staff).await.unwrap(), opted_out);
}

#[sqlx::test(migrator = "tablr_platform::db::MIGRATOR")]
async fn staff_cannot_change_the_profile(pool: PgPool) {
    let db = Db::from_pool(pool);
    let (_, staff) = restaurant(&db).await;
    assert!(matches!(
        set_profile(&db, &staff, chez_marie()).await,
        Err(SetupError::Forbidden)
    ));
}

#[sqlx::test(migrator = "tablr_platform::db::MIGRATOR")]
async fn texts_follow_the_restaurants_languages(pool: PgPool) {
    // Chez Marie offers French and English: no Dutch, and French is required.
    let db = Db::from_pool(pool);
    let (manager, _) = restaurant(&db).await;
    for p in [
        Profile {
            booking_note: Translated::of([("fr", "Terrasse"), ("nl", "Terras")]),
            ..chez_marie()
        },
        Profile {
            cancellation_policy: Translated::of([("en", "24 hours' notice please")]),
            ..chez_marie()
        },
    ] {
        assert!(matches!(
            set_profile(&db, &manager, p).await,
            Err(SetupError::Invalid(_))
        ));
    }
}

#[sqlx::test(migrator = "tablr_platform::db::MIGRATOR")]
async fn one_restaurants_profile_never_reaches_another(pool: PgPool) {
    let db = Db::from_pool(pool);
    let (marie, _) = restaurant(&db).await;
    let (jan, _) = restaurant(&db).await;
    set_profile(&db, &marie, chez_marie()).await.unwrap();

    assert_eq!(profile(&db, &jan).await.unwrap(), Profile::default());
    let jans = Profile {
        cuisines: vec!["italian".into()],
        ..Profile::default()
    };
    set_profile(&db, &jan, jans.clone()).await.unwrap();
    assert_eq!(profile(&db, &marie).await.unwrap(), chez_marie());
    assert_eq!(profile(&db, &jan).await.unwrap(), jans);
    assert!(unisolated_tables(&db).await.unwrap().is_empty());
}
