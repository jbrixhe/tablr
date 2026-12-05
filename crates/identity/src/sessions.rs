//! Tablr's own sessions (ADR 0006): a random token in an HTTP-only cookie,
//! stored only as its SHA-256. Managers and Staff stay logged in while they
//! use Tablr at least once every 30 days; the Agency logs in again every 12
//! hours. A Sensitive Action needs a confirmation at Rauthy in the last 10
//! minutes.

use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use jiff::{SignedDuration, Timestamp};
use sha2::{Digest, Sha256};
use tablr_platform::{
    actor::{Actor, PersonId, Privileged, RestaurantId, Who},
    db::{Db, Tx},
    id,
};

use crate::{IdentityError, memberships::micros, parse_role};

id!(
    /// A session.
    SessionId
);

/// How long a Member's session lasts after its last use.
pub const MEMBER_IDLE: SignedDuration = SignedDuration::from_hours(30 * 24);
/// How long an Agency session lasts after its login, used or not.
pub const AGENCY_LIFETIME: SignedDuration = SignedDuration::from_hours(12);
/// How recent a confirmation a Sensitive Action needs.
pub const CONFIRMATION_WINDOW: SignedDuration = SignedDuration::from_mins(10);
/// `last_seen_at` is written at most this often, not on every request.
const SEEN_EVERY: SignedDuration = SignedDuration::from_mins(1);

/// A logged-in person, from their cookie.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Session {
    pub id: SessionId,
    pub person: PersonId,
    pub agency: bool,
    pub expires_at: Timestamp,
    pub confirmed_at: Timestamp,
    pub passkey: bool,
}

impl Session {
    /// Whether the person confirmed who they are recently enough for a
    /// Sensitive Action.
    pub fn confirmed_recently(&self, now: Timestamp) -> bool {
        now.duration_since(self.confirmed_at) <= CONFIRMATION_WINDOW
    }
}

/// The secret a browser holds: the session cookie's value.
#[derive(Clone, PartialEq, Eq)]
pub struct Token(pub String);

impl std::fmt::Debug for Token {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Token(<redacted>)")
    }
}

impl Token {
    pub(crate) fn random() -> Self {
        Self(random_secret())
    }

    pub(crate) fn hash(&self) -> Vec<u8> {
        sha256(&self.0)
    }
}

pub(crate) fn random_secret() -> String {
    let mut bytes = [0u8; 32];
    getrandom::fill(&mut bytes).expect("the operating system's random source");
    URL_SAFE_NO_PAD.encode(bytes)
}

pub(crate) fn sha256(s: &str) -> Vec<u8> {
    Sha256::digest(s.as_bytes()).to_vec()
}

/// Opens a session for `person` inside a login transaction.
pub(crate) async fn open(
    tx: &mut Tx,
    person: PersonId,
    agency: bool,
    confirmed_at: Timestamp,
    passkey: bool,
    now: Timestamp,
) -> Result<(Token, Session), IdentityError> {
    let token = Token::random();
    let session = Session {
        id: SessionId::new(),
        person,
        agency,
        expires_at: now + if agency { AGENCY_LIFETIME } else { MEMBER_IDLE },
        confirmed_at,
        passkey,
    };
    sqlx::query(
        "INSERT INTO sessions (id, token_hash, person_id, created_at, last_seen_at, expires_at,
                               confirmed_at, passkey)
         VALUES ($1, $2, $3, $4::timestamptz, $4::timestamptz, $5::timestamptz, $6::timestamptz, $7)",
    )
    .bind(session.id)
    .bind(token.hash())
    .bind(person)
    .bind(now.to_string())
    .bind(session.expires_at.to_string())
    .bind(confirmed_at.to_string())
    .bind(passkey)
    .execute(&mut **tx)
    .await?;
    Ok((token, session))
}

type Row = (SessionId, PersonId, bool, i64, i64, i64, bool);

/// The session behind a cookie, if it is still valid. A Member's session is
/// extended by its use.
pub async fn authenticate(
    db: &Db,
    token: &Token,
    now: Timestamp,
) -> Result<Option<Session>, IdentityError> {
    let mut tx = db.begin_privileged(&Privileged::Login).await?;
    let row: Option<Row> = sqlx::query_as(
        "SELECT s.id, s.person_id, p.agency,
                (extract(epoch FROM s.expires_at) * 1000000)::int8,
                (extract(epoch FROM s.confirmed_at) * 1000000)::int8,
                (extract(epoch FROM s.last_seen_at) * 1000000)::int8,
                s.passkey
         FROM sessions s JOIN people p ON p.id = s.person_id
         WHERE s.token_hash = $1 AND s.expires_at > $2::timestamptz",
    )
    .bind(token.hash())
    .bind(now.to_string())
    .fetch_optional(&mut *tx)
    .await?;
    let Some((id, person, agency, expires, confirmed, seen, passkey)) = row else {
        return Ok(None);
    };
    let mut session = Session {
        id,
        person,
        agency,
        expires_at: micros(expires)?,
        confirmed_at: micros(confirmed)?,
        passkey,
    };
    if now.duration_since(micros(seen)?) >= SEEN_EVERY {
        if !agency {
            session.expires_at = now + MEMBER_IDLE;
        }
        sqlx::query(
            "UPDATE sessions SET last_seen_at = $2::timestamptz, expires_at = $3::timestamptz
             WHERE id = $1",
        )
        .bind(id)
        .bind(now.to_string())
        .bind(session.expires_at.to_string())
        .execute(&mut *tx)
        .await?;
    }
    tx.commit().await?;
    Ok(Some(session))
}

/// Ends the session behind a cookie (logging out). Unknown tokens are ignored.
pub async fn close(db: &Db, token: &Token) -> Result<(), IdentityError> {
    let mut tx = db.begin_privileged(&Privileged::Login).await?;
    sqlx::query("DELETE FROM sessions WHERE token_hash = $1")
        .bind(token.hash())
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(())
}

/// The Actor a session acts as inside `restaurant`: the person's Membership
/// there, or the Agency in any Restaurant; confirmed for Sensitive Actions if
/// the session was confirmed in the last 10 minutes.
pub async fn actor_in(
    db: &Db,
    session: &Session,
    restaurant: RestaurantId,
    now: Timestamp,
) -> Result<Actor, IdentityError> {
    if session.agency {
        let mut tx = db.begin_privileged(&Privileged::Login).await?;
        let exists: bool =
            sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM restaurants WHERE id = $1)")
                .bind(restaurant)
                .fetch_one(&mut *tx)
                .await?;
        tx.commit().await?;
        return if exists {
            Ok(Actor {
                restaurant,
                who: Who::Agency {
                    person: session.person,
                },
                confirmed: session.confirmed_recently(now),
            })
        } else {
            Err(IdentityError::NotFound("Restaurant"))
        };
    }
    let mut tx = db.begin_privileged(&Privileged::Login).await?;
    let role: Option<String> = sqlx::query_scalar(
        "SELECT role FROM memberships WHERE restaurant_id = $1 AND person_id = $2",
    )
    .bind(restaurant)
    .bind(session.person)
    .fetch_optional(&mut *tx)
    .await?;
    tx.commit().await?;
    // Not a Member there: the same answer as a Restaurant that does not
    // exist, so nobody learns which Restaurants exist.
    let role = role.ok_or(IdentityError::NotFound("Restaurant"))?;
    Ok(Actor {
        restaurant,
        who: Who::Member {
            person: session.person,
            role: parse_role(&role)?,
        },
        confirmed: session.confirmed_recently(now),
    })
}

/// Deletes expired sessions and login attempts. Returns how many.
pub async fn purge_expired(db: &Db, now: Timestamp) -> Result<u64, IdentityError> {
    let mut tx = db
        .begin_privileged(&Privileged::Job {
            name: "purge expired sessions",
        })
        .await?;
    let sessions = sqlx::query("DELETE FROM sessions WHERE expires_at <= $1::timestamptz")
        .bind(now.to_string())
        .execute(&mut *tx)
        .await?
        .rows_affected();
    let attempts = sqlx::query("DELETE FROM login_attempts WHERE expires_at <= $1::timestamptz")
        .bind(now.to_string())
        .execute(&mut *tx)
        .await?
        .rows_affected();
    tx.commit().await?;
    Ok(sessions + attempts)
}
