//! Paired Devices: a Manager pairs a shared tablet with a one-time code; the
//! tablet then acts with Staff rights until revoked, or unused for 90 days.

use jiff::{SignedDuration, Timestamp};
use serde::Serialize;
use serde_json::json;
use tablr_platform::{
    actor::{Actor, DeviceId, PersonId, Privileged, RestaurantId, Who},
    audit,
    db::Db,
};

use crate::{
    IdentityError,
    memberships::micros,
    sessions::{Token, sha256},
};

/// How long a pairing code works.
pub const CODE_LIFETIME: SignedDuration = SignedDuration::from_mins(10);
/// A device unused this long must be paired again.
pub const DEVICE_IDLE: SignedDuration = SignedDuration::from_hours(90 * 24);
const SEEN_EVERY: SignedDuration = SignedDuration::from_mins(1);
/// No 0/O or 1/I/L: easy to read off a screen and type on a tablet.
const CODE_ALPHABET: &[u8] = b"23456789ABCDEFGHJKMNPQRSTUVWXYZ";

/// A code to type on the device, e.g. `K7Q4-M2XP`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PairingCode {
    pub code: String,
    pub expires_at: Timestamp,
}

/// A Paired Device, as its Restaurant's Managers see it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Device {
    pub id: DeviceId,
    pub name: String,
    pub paired_by: PersonId,
    pub paired_at: Timestamp,
    pub last_seen_at: Timestamp,
    pub revoked_at: Option<Timestamp>,
}

fn new_code() -> String {
    let mut bytes = [0u8; 8];
    getrandom::fill(&mut bytes).expect("the operating system's random source");
    let chars: String = bytes
        .iter()
        // 31 letters: 256 % 31 leaves a bias below 1%, harmless for 40 bits.
        .map(|b| CODE_ALPHABET[usize::from(*b) % CODE_ALPHABET.len()] as char)
        .collect();
    format!("{}-{}", &chars[..4], &chars[4..])
}

/// Normalises what someone typed: case, spaces and dashes do not matter.
fn normalise(code: &str) -> String {
    code.chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .map(|c| c.to_ascii_uppercase())
        .collect()
}

/// Starts pairing a device called `name` (e.g. "Tablette accueil"). A
/// Sensitive Action. Returns the code to type on the device.
pub async fn start_pairing(
    db: &Db,
    actor: &Actor,
    name: &str,
    now: Timestamp,
) -> Result<PairingCode, IdentityError> {
    if !actor.is_manager() {
        return Err(IdentityError::Forbidden);
    }
    if !actor.confirmed {
        return Err(IdentityError::NeedsConfirmation);
    }
    let name = name.trim();
    if name.is_empty() || name.chars().count() > 60 {
        return Err(IdentityError::Invalid(
            "a device name of 1 to 60 characters is required".into(),
        ));
    }
    let person = actor.person().ok_or(IdentityError::Forbidden)?;
    let code = new_code();
    let expires_at = now + CODE_LIFETIME;
    let mut tx = db.begin(actor).await?;
    sqlx::query(
        "INSERT INTO device_pairings (code_hash, restaurant_id, name, started_by, expires_at)
         VALUES ($1, current_restaurant_id(), $2, $3, $4::timestamptz)",
    )
    .bind(sha256(&normalise(&code)))
    .bind(name)
    .bind(person)
    .bind(expires_at.to_string())
    .execute(&mut *tx)
    .await?;
    audit::record(
        &mut tx,
        actor,
        "device.pairing_started",
        json!({ "name": name }),
    )
    .await?;
    tx.commit().await?;
    Ok(PairingCode { code, expires_at })
}

/// A device that entered a valid code: its token (for its cookie) and who
/// it acts as.
#[derive(Debug)]
pub struct Paired {
    pub token: Token,
    pub actor: Actor,
    pub name: String,
}

/// Completes a pairing on the device. The code works once.
pub async fn complete_pairing(
    db: &Db,
    code: &str,
    now: Timestamp,
) -> Result<Paired, IdentityError> {
    // The device does not know its Restaurant yet: found by the code.
    let mut tx = db.begin_privileged(&Privileged::Login).await?;
    let pairing: Option<(RestaurantId, String, PersonId)> = sqlx::query_as(
        "DELETE FROM device_pairings WHERE code_hash = $1 AND expires_at > $2::timestamptz
         RETURNING restaurant_id, name, started_by",
    )
    .bind(sha256(&normalise(code)))
    .bind(now.to_string())
    .fetch_optional(&mut *tx)
    .await?;
    tx.commit().await?;
    let (restaurant, name, started_by) = pairing.ok_or(IdentityError::NotFound("pairing code"))?;

    let id = DeviceId::new();
    let actor = Actor {
        restaurant,
        who: Who::PairedDevice(id),
        confirmed: false,
    };
    let token = Token::random();
    let mut tx = db.begin(&actor).await?;
    sqlx::query(
        "INSERT INTO paired_devices (id, restaurant_id, name, token_hash, paired_by, paired_at,
                                     last_seen_at)
         VALUES ($1, current_restaurant_id(), $2, $3, $4, $5::timestamptz, $5::timestamptz)",
    )
    .bind(id)
    .bind(&name)
    .bind(token.hash())
    .bind(started_by)
    .bind(now.to_string())
    .execute(&mut *tx)
    .await?;
    audit::record(
        &mut tx,
        &actor,
        "device.paired",
        json!({ "device": id, "name": name, "paired_by": started_by }),
    )
    .await?;
    tx.commit().await?;
    Ok(Paired { token, actor, name })
}

/// The device behind a token, as an Actor with Staff rights, unless revoked
/// or unused for 90 days.
pub async fn authenticate(
    db: &Db,
    token: &Token,
    now: Timestamp,
) -> Result<Option<Actor>, IdentityError> {
    let mut tx = db.begin_privileged(&Privileged::Login).await?;
    let row: Option<(DeviceId, RestaurantId, i64)> = sqlx::query_as(
        "SELECT id, restaurant_id, (extract(epoch FROM last_seen_at) * 1000000)::int8
         FROM paired_devices
         WHERE token_hash = $1 AND revoked_at IS NULL AND last_seen_at > $2::timestamptz",
    )
    .bind(token.hash())
    .bind((now - DEVICE_IDLE).to_string())
    .fetch_optional(&mut *tx)
    .await?;
    let Some((id, restaurant, seen)) = row else {
        return Ok(None);
    };
    if now.duration_since(micros(seen)?) >= SEEN_EVERY {
        sqlx::query("UPDATE paired_devices SET last_seen_at = $2::timestamptz WHERE id = $1")
            .bind(id)
            .bind(now.to_string())
            .execute(&mut *tx)
            .await?;
    }
    tx.commit().await?;
    Ok(Some(Actor {
        restaurant,
        who: Who::PairedDevice(id),
        confirmed: false,
    }))
}

/// The Restaurant's devices, newest first, revoked ones included. Managers
/// only.
pub async fn devices(db: &Db, actor: &Actor) -> Result<Vec<Device>, IdentityError> {
    if !actor.is_manager() {
        return Err(IdentityError::Forbidden);
    }
    let mut tx = db.begin(actor).await?;
    type Row = (DeviceId, String, PersonId, i64, i64, Option<i64>);
    let rows: Vec<Row> = sqlx::query_as(
        "SELECT id, name, paired_by,
                (extract(epoch FROM paired_at) * 1000000)::int8,
                (extract(epoch FROM last_seen_at) * 1000000)::int8,
                (extract(epoch FROM revoked_at) * 1000000)::int8
         FROM paired_devices ORDER BY paired_at DESC, id DESC",
    )
    .fetch_all(&mut *tx)
    .await?;
    tx.commit().await?;
    rows.into_iter()
        .map(|(id, name, paired_by, paired, seen, revoked)| {
            Ok(Device {
                id,
                name,
                paired_by,
                paired_at: micros(paired)?,
                last_seen_at: micros(seen)?,
                revoked_at: revoked.map(micros).transpose()?,
            })
        })
        .collect()
}

/// Revokes a device: it stops working at once. A Sensitive Action.
pub async fn revoke(
    db: &Db,
    actor: &Actor,
    device: DeviceId,
    now: Timestamp,
) -> Result<(), IdentityError> {
    if !actor.is_manager() {
        return Err(IdentityError::Forbidden);
    }
    if !actor.confirmed {
        return Err(IdentityError::NeedsConfirmation);
    }
    let mut tx = db.begin(actor).await?;
    let name: Option<String> = sqlx::query_scalar(
        "UPDATE paired_devices SET revoked_at = $2::timestamptz, revoked_by = $3
         WHERE id = $1 AND revoked_at IS NULL RETURNING name",
    )
    .bind(device)
    .bind(now.to_string())
    .bind(actor.person())
    .fetch_optional(&mut *tx)
    .await?;
    let name = name.ok_or(IdentityError::NotFound("Paired Device"))?;
    audit::record(
        &mut tx,
        actor,
        "device.revoked",
        json!({ "device": device, "name": name }),
    )
    .await?;
    tx.commit().await?;
    Ok(())
}

/// Deletes pairing codes nobody used.
pub async fn purge_expired_pairings(db: &Db, now: Timestamp) -> Result<u64, IdentityError> {
    let mut tx = db
        .begin_privileged(&Privileged::Job {
            name: "purge expired pairings",
        })
        .await?;
    let n = sqlx::query("DELETE FROM device_pairings WHERE expires_at <= $1::timestamptz")
        .bind(now.to_string())
        .execute(&mut *tx)
        .await?
        .rows_affected();
    tx.commit().await?;
    Ok(n)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codes_are_easy_to_read_and_type() {
        for _ in 0..200 {
            let code = new_code();
            assert_eq!(code.len(), 9);
            assert_eq!(&code[4..5], "-");
            assert!(
                code.chars()
                    .all(|c| c == '-' || CODE_ALPHABET.contains(&(c as u8)))
            );
        }
        assert_eq!(normalise(" k7q4 - m2xp "), "K7Q4M2XP");
    }
}
