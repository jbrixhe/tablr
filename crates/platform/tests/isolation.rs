//! Restaurant isolation (ADR 0005): an Actor's transaction sees and changes only
//! its own Restaurant; the privileged path sees all of them.

use sqlx::PgPool;
use tablr_platform::{
    actor::{Actor, PersonId, Privileged, RestaurantId, Role, Who},
    db::{Db, unisolated_tables},
};

const JOB: Privileged = Privileged::Job { name: "test setup" };

fn member_of(restaurant: RestaurantId) -> Actor {
    Actor {
        restaurant,
        who: Who::Member {
            person: PersonId::new(),
            role: Role::Manager,
        },
        confirmed: true,
    }
}

/// A Restaurant table like the real ones will be, with one Guest in each of two
/// Restaurants.
async fn two_restaurants(pool: PgPool) -> (Db, RestaurantId, RestaurantId) {
    let db = Db::from_pool(pool);
    let (a, b) = (RestaurantId::new(), RestaurantId::new());
    let mut tx = db.begin_privileged(&JOB).await.unwrap();
    for sql in [
        "CREATE TABLE probe_rows (restaurant_id uuid NOT NULL, name text NOT NULL)",
        "SELECT isolate_by_restaurant('probe_rows')",
    ] {
        sqlx::query(sql).execute(&mut *tx).await.unwrap();
    }
    for (restaurant, name) in [(a, "Marie Dupont"), (b, "Jan Peeters")] {
        sqlx::query("INSERT INTO probe_rows VALUES ($1, $2)")
            .bind(restaurant)
            .bind(name)
            .execute(&mut *tx)
            .await
            .unwrap();
    }
    tx.commit().await.unwrap();
    (db, a, b)
}

async fn names_seen_by(db: &Db, actor: &Actor) -> Vec<String> {
    let mut tx = db.begin(actor).await.unwrap();
    sqlx::query_scalar("SELECT name FROM probe_rows ORDER BY name")
        .fetch_all(&mut *tx)
        .await
        .unwrap()
}

#[sqlx::test(migrator = "tablr_platform::db::MIGRATOR")]
async fn an_actor_sees_only_its_restaurant(pool: PgPool) {
    let (db, a, b) = two_restaurants(pool).await;
    assert_eq!(names_seen_by(&db, &member_of(a)).await, ["Marie Dupont"]);
    assert_eq!(names_seen_by(&db, &member_of(b)).await, ["Jan Peeters"]);
}

#[sqlx::test(migrator = "tablr_platform::db::MIGRATOR")]
async fn a_forgotten_filter_still_finds_nothing_elsewhere(pool: PgPool) {
    // Even asking for the other Restaurant by id returns nothing.
    let (db, a, b) = two_restaurants(pool).await;
    let mut tx = db.begin(&member_of(a)).await.unwrap();
    let found: Vec<String> =
        sqlx::query_scalar("SELECT name FROM probe_rows WHERE restaurant_id = $1")
            .bind(b)
            .fetch_all(&mut *tx)
            .await
            .unwrap();
    assert!(found.is_empty());
}

#[sqlx::test(migrator = "tablr_platform::db::MIGRATOR")]
async fn an_actor_cannot_write_into_another_restaurant(pool: PgPool) {
    let (db, a, b) = two_restaurants(pool).await;
    let mut tx = db.begin(&member_of(a)).await.unwrap();
    let err = sqlx::query("INSERT INTO probe_rows VALUES ($1, 'Intruder')")
        .bind(b)
        .execute(&mut *tx)
        .await
        .unwrap_err();
    assert_eq!(
        err.as_database_error().and_then(|e| e.code()).as_deref(),
        Some("42501"), // insufficient_privilege: violates the row-level security policy
    );
}

#[sqlx::test(migrator = "tablr_platform::db::MIGRATOR")]
async fn an_actor_cannot_change_or_delete_another_restaurants_rows(pool: PgPool) {
    let (db, a, _) = two_restaurants(pool).await;
    let mut tx = db.begin(&member_of(a)).await.unwrap();
    let updated = sqlx::query("UPDATE probe_rows SET name = 'Changed'")
        .execute(&mut *tx)
        .await
        .unwrap()
        .rows_affected();
    let deleted = sqlx::query("DELETE FROM probe_rows")
        .execute(&mut *tx)
        .await
        .unwrap()
        .rows_affected();
    assert_eq!((updated, deleted), (1, 1), "only its own Guest");
    tx.rollback().await.unwrap();
}

#[sqlx::test(migrator = "tablr_platform::db::MIGRATOR")]
async fn an_actor_cannot_move_a_row_to_another_restaurant(pool: PgPool) {
    let (db, a, b) = two_restaurants(pool).await;
    let mut tx = db.begin(&member_of(a)).await.unwrap();
    let err = sqlx::query("UPDATE probe_rows SET restaurant_id = $1")
        .bind(b)
        .execute(&mut *tx)
        .await
        .unwrap_err();
    assert_eq!(
        err.as_database_error().and_then(|e| e.code()).as_deref(),
        Some("42501")
    );
}

#[sqlx::test(migrator = "tablr_platform::db::MIGRATOR")]
async fn without_a_restaurant_every_isolated_table_looks_empty(pool: PgPool) {
    let (db, _, _) = two_restaurants(pool).await;
    let mut tx = db.begin_privileged(&JOB).await.unwrap();
    sqlx::query("SET LOCAL ROLE tablr_app")
        .execute(&mut *tx)
        .await
        .unwrap();
    let count: i64 = sqlx::query_scalar("SELECT count(*) FROM probe_rows")
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    assert_eq!(count, 0);
}

#[sqlx::test(migrator = "tablr_platform::db::MIGRATOR")]
async fn the_scope_ends_with_the_transaction(pool: PgPool) {
    // Pooled connections are reused: the next transaction must not inherit
    // the previous Actor's Restaurant or role.
    let (db, a, _) = two_restaurants(pool).await;
    db.begin(&member_of(a))
        .await
        .unwrap()
        .commit()
        .await
        .unwrap();
    let mut tx = db.begin_privileged(&JOB).await.unwrap();
    let (role, restaurant): (String, Option<String>) = sqlx::query_as(
        "SELECT current_user::text, nullif(current_setting('app.restaurant_id', true), '')",
    )
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    assert_ne!(role, "tablr_app");
    assert_eq!(restaurant, None);
}

#[sqlx::test(migrator = "tablr_platform::db::MIGRATOR")]
async fn the_privileged_path_sees_every_restaurant(pool: PgPool) {
    let (db, _, _) = two_restaurants(pool).await;
    let mut tx = db.begin_privileged(&JOB).await.unwrap();
    let count: i64 = sqlx::query_scalar("SELECT count(*) FROM probe_rows")
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    assert_eq!(count, 2);
}

#[sqlx::test(migrator = "tablr_platform::db::MIGRATOR")]
async fn every_restaurant_table_is_isolated(pool: PgPool) {
    // The guard every future migration is held to.
    let db = Db::from_pool(pool);
    assert_eq!(unisolated_tables(&db).await.unwrap(), Vec::<String>::new());
}

#[sqlx::test(migrator = "tablr_platform::db::MIGRATOR")]
async fn the_guard_catches_a_forgotten_table(pool: PgPool) {
    let db = Db::from_pool(pool);
    let mut tx = db.begin_privileged(&JOB).await.unwrap();
    sqlx::query("CREATE TABLE notes (restaurant_id uuid NOT NULL, body text)")
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(unisolated_tables(&db).await.unwrap(), ["notes"]);
}

#[sqlx::test(migrator = "tablr_platform::db::MIGRATOR")]
async fn a_view_that_reads_past_isolation_is_reported(pool: PgPool) {
    let db = Db::from_pool(pool.clone());
    sqlx::query("CREATE VIEW leaky AS SELECT id AS restaurant_id, name FROM restaurants")
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query(
        "CREATE VIEW careful WITH (security_invoker = true) AS
         SELECT id AS restaurant_id, name FROM restaurants",
    )
    .execute(&pool)
    .await
    .unwrap();
    assert_eq!(unisolated_tables(&db).await.unwrap(), ["leaky"]);
}
