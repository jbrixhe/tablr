//! Database access: one PostgreSQL database, one migration stream.
//!
//! Migrations live in `migrations/` at the repository root and are embedded in
//! the binary. Tests get their own database each with
//! `#[sqlx::test(migrator = "tablr_platform::db::MIGRATOR")]`.

use std::time::Duration;

pub use sqlx::PgPool;
use sqlx::{migrate::Migrator, postgres::PgPoolOptions};

/// Every migration, embedded at compile time.
pub static MIGRATOR: Migrator = sqlx::migrate!("../../migrations");

/// Opens a pool to `url`. Fails fast if the database is unreachable.
pub async fn connect(url: &str) -> Result<PgPool, sqlx::Error> {
    PgPoolOptions::new()
        .max_connections(10)
        .acquire_timeout(Duration::from_secs(5))
        .connect(url)
        .await
}

/// Applies the migrations that have not run yet.
pub async fn migrate(pool: &PgPool) -> Result<(), sqlx::migrate::MigrateError> {
    MIGRATOR.run(pool).await
}

/// Whether the database answers a trivial query.
pub async fn is_reachable(pool: &PgPool) -> bool {
    sqlx::query("SELECT 1").execute(pool).await.is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[sqlx::test(migrator = "MIGRATOR")]
    async fn migrations_enable_btree_gist(pool: PgPool) {
        let installed: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM pg_extension WHERE extname = 'btree_gist')",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        assert!(installed);
    }

    #[sqlx::test(migrator = "MIGRATOR")]
    async fn each_test_gets_its_own_database(pool: PgPool) {
        // Writes here are invisible to every other test: sqlx::test creates a fresh
        // database per test and drops it afterwards.
        sqlx::query("CREATE TABLE scratch (id int)")
            .execute(&pool)
            .await
            .unwrap();
        assert!(is_reachable(&pool).await);
    }

    #[sqlx::test(migrator = "MIGRATOR")]
    async fn an_exclusion_constraint_rejects_overlapping_holds(pool: PgPool) {
        // The shape ADR 0001 relies on: one Table, overlapping periods, rejected.
        sqlx::query(
            "CREATE TABLE holds (
                table_id int NOT NULL,
                period tstzrange NOT NULL,
                EXCLUDE USING gist (table_id WITH =, period WITH &&)
            )",
        )
        .execute(&pool)
        .await
        .unwrap();
        let insert = |table: i32, period: &'static str| {
            sqlx::query("INSERT INTO holds VALUES ($1, $2::tstzrange)")
                .bind(table)
                .bind(period)
                .execute(&pool)
        };

        insert(1, "[2027-01-15 19:00+01, 2027-01-15 21:00+01)")
            .await
            .unwrap();
        insert(2, "[2027-01-15 19:00+01, 2027-01-15 21:00+01)")
            .await
            .unwrap();
        insert(1, "[2027-01-15 21:00+01, 2027-01-15 23:00+01)")
            .await
            .unwrap();

        let err = insert(1, "[2027-01-15 20:00+01, 2027-01-15 22:00+01)")
            .await
            .unwrap_err();
        assert_eq!(
            err.as_database_error().and_then(|e| e.code()).as_deref(),
            Some("23P01"), // exclusion_violation
        );
    }
}
