//! Writing to a Restaurant's Audit Log. Every module records its own
//! Sensitive Actions here, inside the transaction that makes them, so an
//! action and its record commit or roll back together.

use serde_json::Value;

use crate::{
    actor::{Actor, Who},
    db::Tx,
    id,
};

id!(
    /// An Audit Log entry.
    EntryId
);

/// Records `action` (dotted, e.g. `membership.invited`) by `actor` in the
/// Restaurant of `tx`. `details` says what changed; never Guest contact
/// details.
pub async fn record(
    tx: &mut Tx,
    actor: &Actor,
    action: &str,
    details: Value,
) -> Result<(), sqlx::Error> {
    let (person, device, agency) = match actor.who {
        Who::Member { person, .. } => (Some(person), None, false),
        Who::Agency { person } => (Some(person), None, true),
        Who::PairedDevice(device) => (None, Some(device), false),
        Who::Public => (None, None, false),
    };
    sqlx::query(
        "INSERT INTO audit_log (id, restaurant_id, person_id, device_id, agency, action, details)
         VALUES ($1, current_restaurant_id(), $2, $3, $4, $5, $6)",
    )
    .bind(EntryId::new())
    .bind(person)
    .bind(device)
    .bind(agency)
    .bind(action)
    .bind(sqlx::types::Json(details))
    .execute(&mut **tx)
    .await?;
    Ok(())
}

/// Records `action` done by Tablr itself (a background job) in
/// `restaurant`, within a privileged transaction.
pub async fn record_by_tablr(
    tx: &mut Tx,
    restaurant: crate::actor::RestaurantId,
    action: &str,
    details: Value,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO audit_log (id, restaurant_id, action, details) VALUES ($1, $2, $3, $4)",
    )
    .bind(EntryId::new())
    .bind(restaurant)
    .bind(action)
    .bind(sqlx::types::Json(details))
    .execute(&mut **tx)
    .await?;
    Ok(())
}

/// How long the Audit Log keeps an entry.
pub const KEPT_FOR_DAYS: i64 = 365;

/// Deletes the entries older than [`KEPT_FOR_DAYS`]: a privileged job.
pub async fn forget_old(db: &crate::db::Db, now: jiff::Timestamp) -> Result<u64, sqlx::Error> {
    let mut tx = db
        .begin_privileged(&crate::actor::Privileged::Job {
            name: "forget old audit log entries",
        })
        .await?;
    let gone = sqlx::query(
        "DELETE FROM audit_log WHERE at < $1::timestamptz - make_interval(days => $2::int)",
    )
    .bind(now.to_string())
    .bind(KEPT_FOR_DAYS as i32)
    .execute(&mut *tx)
    .await?
    .rows_affected();
    tx.commit().await?;
    Ok(gone)
}
