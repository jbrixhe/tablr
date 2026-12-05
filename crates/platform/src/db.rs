//! Database access: one PostgreSQL database, one migration stream, and
//! transactions scoped to a Restaurant (ADR 0005).
//!
//! Migrations live in `migrations/` at the repository root and are embedded in
//! the binary. Tests get their own database each with
//! `#[sqlx::test(migrator = "tablr_platform::db::MIGRATOR")]`.

use std::time::Duration;

pub use sqlx::PgPool;
use sqlx::{Postgres, Transaction, migrate::Migrator, postgres::PgPoolOptions};

use crate::actor::{Actor, Privileged};

/// Every migration, embedded at compile time.
pub static MIGRATOR: Migrator = sqlx::migrate!("../../migrations");

/// A transaction from [`Db::begin`] or [`Db::begin_privileged`].
pub type Tx = Transaction<'static, Postgres>;

/// The database. Modules get transactions only through [`Db::begin`] (one
/// Restaurant, Row-Level Security applies) or [`Db::begin_privileged`] (all
/// Restaurants, for an explicit reason).
#[derive(Clone)]
pub struct Db {
    pool: PgPool,
}

impl Db {
    /// Opens a pool to `url`. Fails fast if the database is unreachable.
    pub async fn connect(url: &str) -> Result<Self, sqlx::Error> {
        let pool = PgPoolOptions::new()
            .max_connections(10)
            .acquire_timeout(Duration::from_secs(5))
            .connect(url)
            .await?;
        Ok(Self { pool })
    }

    /// Wraps an existing pool, e.g. the one `sqlx::test` provides.
    pub fn from_pool(pool: PgPool) -> Self {
        Self { pool }
    }

    /// Applies the migrations that have not run yet.
    pub async fn migrate(&self) -> Result<(), sqlx::migrate::MigrateError> {
        MIGRATOR.run(&self.pool).await
    }

    /// Whether the database answers a trivial query.
    pub async fn is_reachable(&self) -> bool {
        sqlx::query("SELECT 1").execute(&self.pool).await.is_ok()
    }

    /// A transaction that sees and changes only `actor`'s Restaurant: it runs as
    /// `tablr_app`, which Row-Level Security applies to, with
    /// `app.restaurant_id` set. Both last until the transaction ends.
    pub async fn begin(&self, actor: &Actor) -> Result<Tx, sqlx::Error> {
        let mut tx = self.pool.begin().await?;
        sqlx::query("SET LOCAL ROLE tablr_app")
            .execute(&mut *tx)
            .await?;
        sqlx::query("SELECT set_config('app.restaurant_id', $1, true)")
            .bind(actor.restaurant.to_string())
            .execute(&mut *tx)
            .await?;
        Ok(tx)
    }

    /// A transaction across all Restaurants, bypassing Row-Level Security.
    pub async fn begin_privileged(&self, why: &Privileged) -> Result<Tx, sqlx::Error> {
        match why {
            // Every request with a session goes through here: not worth an
            // info line each time.
            Privileged::Login | Privileged::Outbox => {
                tracing::debug!(?why, "privileged database transaction")
            }
            _ => tracing::info!(?why, "privileged database transaction"),
        }
        self.pool.begin().await
    }
}

/// Tables with a `restaurant_id` column that lack Row-Level Security or the
/// `restaurant_isolation` policy, and views with one that would read past it
/// (not `security_invoker`). Must always be empty (checked in tests).
pub async fn unisolated_tables(db: &Db) -> Result<Vec<String>, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT c.relname::text
         FROM pg_class c
         JOIN pg_namespace n ON n.oid = c.relnamespace
         JOIN pg_attribute a ON a.attrelid = c.oid AND a.attname = 'restaurant_id' AND NOT a.attisdropped
         WHERE n.nspname = 'public'
           AND (
             -- A table without the isolation policy.
             (c.relkind IN ('r', 'p')
              AND (NOT c.relrowsecurity
                   OR NOT EXISTS (SELECT 1 FROM pg_policy p
                                  WHERE p.polrelid = c.oid AND p.polname = 'restaurant_isolation')))
             -- A view that reads its tables as its owner, past their policies.
             OR (c.relkind = 'v'
                 AND NOT coalesce('security_invoker=true' = ANY (c.reloptions), false))
           )
         ORDER BY 1",
    )
    .fetch_all(&db.pool)
    .await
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
        assert!(Db::from_pool(pool).is_reachable().await);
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
