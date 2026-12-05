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
