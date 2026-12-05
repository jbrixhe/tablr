//! Setting up a Restaurant's layout, through the Actor-scoped database.

use sqlx::PgPool;
use tablr_platform::{
    actor::{Actor, DeviceId, PersonId, Privileged, Role, Who},
    db::{Db, unisolated_tables},
};
use tablr_restaurants::{
    SetupError,
    layout::{
        self, AreaId, NewRestaurant, PartySizes, Restaurant, TableId, add_area, add_combination,
        add_table, create_restaurant,
    },
    text::Translated,
};

const AGENCY: Privileged = Privileged::Agency {
    person: PersonId(uuid::Uuid::nil()),
};

fn as_role(restaurant: &Restaurant, role: Role) -> Actor {
    Actor {
        restaurant: restaurant.id,
        who: Who::Member {
            person: PersonId::new(),
            role,
        },
        confirmed: true,
    }
}

async fn new_restaurant(db: &Db, name: &str) -> (Restaurant, Actor) {
    let restaurant = create_restaurant(
        db,
        &AGENCY,
        NewRestaurant {
            name: name.into(),
            time_zone: None,
            languages: None,
        },
    )
    .await
    .unwrap();
    let manager = as_role(&restaurant, Role::Manager);
    (restaurant, manager)
}

fn sizes(min: i32, max: i32) -> PartySizes {
    PartySizes::new(min, max).unwrap()
}

async fn terrace(db: &Db, manager: &Actor) -> AreaId {
    add_area(
        db,
        manager,
        Translated::of([("fr", "Terrasse"), ("en", "Terrace")]),
    )
    .await
    .unwrap()
    .id
}

async fn table(db: &Db, manager: &Actor, area: AreaId, name: &str) -> TableId {
    add_table(db, manager, area, name, sizes(2, 4))
        .await
        .unwrap()
        .id
}

#[sqlx::test(migrator = "tablr_platform::db::MIGRATOR")]
async fn a_new_restaurant_defaults_to_brussels_in_french_and_english(pool: PgPool) {
    let db = Db::from_pool(pool);
    let (restaurant, manager) = new_restaurant(&db, "Chez Marie").await;
    assert_eq!(restaurant.time_zone, "Europe/Brussels");
    assert_eq!(restaurant.languages, ["fr", "en"]);
    assert_eq!(layout::restaurant(&db, &manager).await.unwrap(), restaurant);
}

#[sqlx::test(migrator = "tablr_platform::db::MIGRATOR")]
async fn only_the_agency_creates_restaurants(pool: PgPool) {
    let db = Db::from_pool(pool);
    let job = Privileged::Job { name: "nightly" };
    let new = NewRestaurant {
        name: "Chez Marie".into(),
        time_zone: None,
        languages: None,
    };
    assert!(matches!(
        create_restaurant(&db, &job, new).await,
        Err(SetupError::Forbidden)
    ));
}

#[sqlx::test(migrator = "tablr_platform::db::MIGRATOR")]
async fn a_restaurant_needs_a_known_time_zone(pool: PgPool) {
    let db = Db::from_pool(pool);
    let new = NewRestaurant {
        name: "Chez Marie".into(),
        time_zone: Some("Europe/Bruxelles".into()),
        languages: None,
    };
    assert!(matches!(
        create_restaurant(&db, &AGENCY, new).await,
        Err(SetupError::Invalid(_))
    ));
}

#[sqlx::test(migrator = "tablr_platform::db::MIGRATOR")]
async fn a_manager_lays_out_areas_tables_and_combinations(pool: PgPool) {
    let db = Db::from_pool(pool);
    let (_, manager) = new_restaurant(&db, "Chez Marie").await;
    let area = terrace(&db, &manager).await;
    let t1 = table(&db, &manager, area, "T1").await;
    let t2 = table(&db, &manager, area, "T2").await;
    let combo = add_combination(&db, &manager, "T1+T2", &[t2, t1, t1], sizes(5, 8))
        .await
        .unwrap();

    let layout = layout::layout(&db, &manager).await.unwrap();
    assert_eq!(layout.areas.len(), 1);
    assert_eq!(layout.areas[0].name.get("en", "fr"), Some("Terrace"));
    let names: Vec<_> = layout.tables.iter().map(|t| t.name.as_str()).collect();
    assert_eq!(names, ["T1", "T2"]);
    assert_eq!(layout.combinations, std::slice::from_ref(&combo));
    let mut expected = vec![t1, t2];
    expected.sort();
    assert_eq!(combo.tables, expected, "sorted, duplicates removed");
    assert_eq!(combo.area, area);
}

#[sqlx::test(migrator = "tablr_platform::db::MIGRATOR")]
async fn staff_and_devices_cannot_change_the_layout(pool: PgPool) {
    let db = Db::from_pool(pool);
    let (restaurant, _) = new_restaurant(&db, "Chez Marie").await;
    let name = Translated::of([("fr", "Bar")]);
    let staff = as_role(&restaurant, Role::Staff);
    let device = Actor {
        restaurant: restaurant.id,
        who: Who::PairedDevice(DeviceId::new()),
        confirmed: true,
    };
    for actor in [staff, device] {
        assert!(matches!(
            add_area(&db, &actor, name.clone()).await,
            Err(SetupError::Forbidden)
        ));
    }
}

#[sqlx::test(migrator = "tablr_platform::db::MIGRATOR")]
async fn area_names_need_the_default_language(pool: PgPool) {
    let db = Db::from_pool(pool);
    let (_, manager) = new_restaurant(&db, "Chez Marie").await;
    let result = add_area(&db, &manager, Translated::of([("en", "Terrace")])).await;
    assert!(matches!(result, Err(SetupError::Invalid(_))));
}

#[sqlx::test(migrator = "tablr_platform::db::MIGRATOR")]
async fn table_names_are_unique_in_a_restaurant(pool: PgPool) {
    let db = Db::from_pool(pool);
    let (_, manager) = new_restaurant(&db, "Chez Marie").await;
    let area = terrace(&db, &manager).await;
    table(&db, &manager, area, "T1").await;
    assert!(matches!(
        add_table(&db, &manager, area, "T1", sizes(2, 2)).await,
        Err(SetupError::NameTaken(name)) if name == "T1"
    ));
}

#[sqlx::test(migrator = "tablr_platform::db::MIGRATOR")]
async fn a_combination_needs_two_tables_in_one_area(pool: PgPool) {
    let db = Db::from_pool(pool);
    let (_, manager) = new_restaurant(&db, "Chez Marie").await;
    let outside = terrace(&db, &manager).await;
    let inside = add_area(&db, &manager, Translated::of([("fr", "Salle")]))
        .await
        .unwrap()
        .id;
    let t1 = table(&db, &manager, outside, "T1").await;
    let t2 = table(&db, &manager, inside, "T2").await;

    assert!(matches!(
        add_combination(&db, &manager, "solo", &[t1, t1], sizes(2, 4)).await,
        Err(SetupError::Invalid(_))
    ));
    assert!(matches!(
        add_combination(&db, &manager, "split", &[t1, t2], sizes(5, 8)).await,
        Err(SetupError::Invalid(_))
    ));
}

#[sqlx::test(migrator = "tablr_platform::db::MIGRATOR")]
async fn a_restaurant_never_sees_or_uses_another_restaurants_layout(pool: PgPool) {
    let db = Db::from_pool(pool);
    let (marie, marie_manager) = new_restaurant(&db, "Chez Marie").await;
    let (_, jan_manager) = new_restaurant(&db, "Bij Jan").await;
    let marie_area = terrace(&db, &marie_manager).await;
    let marie_table = table(&db, &marie_manager, marie_area, "T1").await;

    // Jan's Manager sees only Jan's Restaurant and an empty layout.
    let jan = layout::restaurant(&db, &jan_manager).await.unwrap();
    assert_ne!(jan.id, marie.id);
    let jan_layout = layout::layout(&db, &jan_manager).await.unwrap();
    assert!(jan_layout.areas.is_empty() && jan_layout.tables.is_empty());

    // Nor can Jan's Manager build on Marie's Area or Tables.
    assert!(matches!(
        add_table(&db, &jan_manager, marie_area, "T9", sizes(2, 2)).await,
        Err(SetupError::NotFound("Area"))
    ));
    let jan_area = terrace(&db, &jan_manager).await;
    let jan_table = table(&db, &jan_manager, jan_area, "T1").await;
    assert!(matches!(
        add_combination(
            &db,
            &jan_manager,
            "steal",
            &[jan_table, marie_table],
            sizes(4, 8)
        )
        .await,
        Err(SetupError::NotFound("Table"))
    ));
}

#[sqlx::test(migrator = "tablr_platform::db::MIGRATOR")]
async fn every_layout_table_is_isolated(pool: PgPool) {
    let db = Db::from_pool(pool);
    assert_eq!(unisolated_tables(&db).await.unwrap(), Vec::<String>::new());
}
