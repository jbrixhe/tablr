//! The Guest's private link to their Booking: whoever holds its token may see,
//! change and cancel that one Booking, as the public Actor. Only the token's
//! SHA-256 is stored.

use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use sha2::{Digest, Sha256};
use tablr_platform::{
    actor::{Actor, Who},
    db::Db,
};

use crate::{Booking, BookingError, BookingId, lifecycle::load};

/// A manage token. Never printed.
#[derive(Clone, PartialEq, Eq)]
pub struct ManageToken(String);

impl std::fmt::Debug for ManageToken {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("ManageToken(<redacted>)")
    }
}

impl ManageToken {
    pub(crate) fn new() -> Self {
        let mut bytes = [0u8; 32];
        getrandom::fill(&mut bytes).expect("the operating system's random source");
        Self(URL_SAFE_NO_PAD.encode(bytes))
    }

    /// A token as the Guest's browser sent it.
    pub fn from_presented(token: &str) -> Self {
        Self(token.to_owned())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    pub(crate) fn hash(&self) -> Vec<u8> {
        Sha256::digest(self.0.as_bytes()).to_vec()
    }
}

/// The Booking this token opens, in the Actor's Restaurant. Public Actors only;
/// an unknown token is `NotFound`.
pub async fn by_token(
    db: &Db,
    actor: &Actor,
    token: &ManageToken,
) -> Result<Booking, BookingError> {
    find(db, actor, token).await.map(|(_, b)| b)
}

/// The id and Booking for a token.
pub async fn find(
    db: &Db,
    actor: &Actor,
    token: &ManageToken,
) -> Result<(BookingId, Booking), BookingError> {
    if actor.who != Who::Public {
        return Err(BookingError::Forbidden);
    }
    let mut tx = db.begin(actor).await?;
    let id: Option<BookingId> =
        sqlx::query_scalar("SELECT id FROM bookings WHERE manage_token_hash = $1")
            .bind(token.hash())
            .fetch_optional(&mut *tx)
            .await?;
    let id = id.ok_or(BookingError::NotFound)?;
    let booking = load(&mut tx, id, false).await?;
    tx.commit().await?;
    Ok((id, booking))
}
