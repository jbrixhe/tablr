//! Rebuilding Restaurant websites when what they show changes (ADR 0002).
//!
//! Database triggers mark a Restaurant's site as changed when its Profile,
//! Weekly Schedule, name or languages change. Once nothing has changed for a
//! minute, the job calls the Restaurant's deploy hook (e.g. a Cloudflare
//! Pages deploy hook) once; a failed call is tried again ten minutes later.

use jiff::{SignedDuration, Timestamp};
use tablr_platform::{
    actor::{Privileged, RestaurantId},
    db::Db,
};

/// Changes settle this long before the site is rebuilt.
pub const QUIET_FOR: SignedDuration = SignedDuration::from_mins(1);
/// A failed call is tried again after this long.
pub const RETRY_AFTER: SignedDuration = SignedDuration::from_mins(10);

const JOB: Privileged = Privileged::Job {
    name: "rebuild websites",
};

/// Sets (or with `None` removes) a Restaurant's deploy hook. The next change
/// to what its site shows will call it.
pub async fn set_hook(
    db: &Db,
    restaurant: RestaurantId,
    url: Option<&str>,
) -> Result<(), sqlx::Error> {
    let job = Privileged::Job {
        name: "set website deploy hook",
    };
    let mut tx = db.begin_privileged(&job).await?;
    match url {
        Some(url) => {
            sqlx::query(
                "INSERT INTO site_hooks (restaurant_id, url) VALUES ($1, $2)
                 ON CONFLICT (restaurant_id) DO UPDATE
                 SET url = EXCLUDED.url, failed_at = NULL",
            )
            .bind(restaurant)
            .bind(url)
            .execute(&mut *tx)
            .await?;
        }
        None => {
            sqlx::query("DELETE FROM site_hooks WHERE restaurant_id = $1")
                .bind(restaurant)
                .execute(&mut *tx)
                .await?;
        }
    }
    tx.commit().await
}

/// How one round went.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Round {
    pub rebuilt: usize,
    pub failed: usize,
}

/// Calls the deploy hook of every Restaurant whose site changed and has been
/// quiet since, and is not waiting to retry a failed call.
pub async fn rebuild_due(
    db: &Db,
    http: &reqwest::Client,
    now: Timestamp,
) -> Result<Round, sqlx::Error> {
    let mut tx = db.begin_privileged(&JOB).await?;
    // changed_at as text goes back to Postgres exactly.
    let due: Vec<(RestaurantId, String, String)> = sqlx::query_as(
        "SELECT restaurant_id, url, changed_at::text FROM site_hooks
         WHERE changed_at IS NOT NULL
           AND (rebuilt_at IS NULL OR rebuilt_at < changed_at)
           AND changed_at <= $1::timestamptz
           AND (failed_at IS NULL OR failed_at <= $2::timestamptz)",
    )
    .bind((now - QUIET_FOR).to_string())
    .bind((now - RETRY_AFTER).to_string())
    .fetch_all(&mut *tx)
    .await?;
    tx.commit().await?;

    let mut round = Round::default();
    for (restaurant, url, changed_at) in due {
        let ok = match http.post(&url).send().await {
            Ok(r) if r.status().is_success() => true,
            Ok(r) => {
                tracing::warn!(%restaurant, status = r.status().as_u16(), "website deploy hook refused");
                false
            }
            Err(error) => {
                tracing::warn!(%restaurant, error = %error.without_url(), "website deploy hook unreachable");
                false
            }
        };
        let mut tx = db.begin_privileged(&JOB).await?;
        // Rebuilt as of the change it saw: a change made during the call
        // leaves the site due again.
        sqlx::query(
            "UPDATE site_hooks
             SET failed_at = CASE WHEN $3 THEN NULL ELSE $2::timestamptz END,
                 rebuilt_at = CASE WHEN $3 THEN $4::timestamptz ELSE rebuilt_at END
             WHERE restaurant_id = $1",
        )
        .bind(restaurant)
        .bind(now.to_string())
        .bind(ok)
        .bind(&changed_at)
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        if ok {
            tracing::info!(%restaurant, "website rebuild requested");
            round.rebuilt += 1;
        } else {
            round.failed += 1;
        }
    }
    Ok(round)
}
