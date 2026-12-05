//! Reading a Restaurant's Audit Log (writing is `tablr_platform::audit`).

use jiff::Timestamp;
use serde::Serialize;
use serde_json::Value;
use tablr_platform::{
    actor::{Actor, DeviceId, PersonId},
    audit::EntryId,
    db::Db,
};

use crate::{IdentityError, memberships::micros};

/// One Audit Log entry.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Entry {
    pub id: EntryId,
    pub at: Timestamp,
    pub by: By,
    pub action: String,
    pub details: Value,
}

/// Who acted.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum By {
    /// A Member; `name` is `None` once they have left the Restaurant.
    Member {
        person: PersonId,
        name: Option<String>,
    },
    Agency {
        person: PersonId,
    },
    PairedDevice {
        device: DeviceId,
    },
    Tablr,
}

type Row = (
    EntryId,
    i64,
    Option<PersonId>,
    Option<String>,
    Option<DeviceId>,
    bool,
    String,
    sqlx::types::Json<Value>,
);

/// The newest entries first, `limit` at most (1–200), older than `before`
/// if given (for the next page). Managers only.
pub async fn audit_log(
    db: &Db,
    actor: &Actor,
    before: Option<EntryId>,
    limit: i64,
) -> Result<Vec<Entry>, IdentityError> {
    if !actor.is_manager() {
        return Err(IdentityError::Forbidden);
    }
    let mut tx = db.begin(actor).await?;
    let rows: Vec<Row> = sqlx::query_as(
        "SELECT a.id, (extract(epoch FROM a.at) * 1000000)::int8, a.person_id, p.name,
                a.device_id, a.agency, a.action, a.details
         FROM audit_log a LEFT JOIN people p ON p.id = a.person_id
         WHERE $1::uuid IS NULL
            OR (a.at, a.id) < (SELECT at, id FROM audit_log WHERE id = $1)
         ORDER BY a.at DESC, a.id DESC
         LIMIT $2",
    )
    .bind(before)
    .bind(limit.clamp(1, 200))
    .fetch_all(&mut *tx)
    .await?;
    tx.commit().await?;
    rows.into_iter()
        .map(|(id, at, person, name, device, agency, action, details)| {
            let by = match (person, device, agency) {
                (Some(person), _, true) => By::Agency { person },
                (Some(person), _, false) => By::Member { person, name },
                (None, Some(device), _) => By::PairedDevice { device },
                (None, None, _) => By::Tablr,
            };
            Ok(Entry {
                id,
                at: micros(at)?,
                by,
                action,
                details: details.0,
            })
        })
        .collect()
}
