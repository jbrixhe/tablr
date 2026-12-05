//! Restaurant setup: Areas, Tables, Table Combinations, Seatings, the Weekly Schedule and Schedule Exceptions, booking rules (Booking Window, Minimum Notice, Change Cutoff, Approval Threshold) and the Restaurant Profile.
//!
//! Every function takes the [`Actor`](tablr_platform::actor::Actor) it acts
//! for; most changes need a Manager (Staff may add Schedule Exceptions).
//! Every change a Manager alone may make is a Sensitive Action: it also
//! needs a recent confirmation of who they are. Every change is recorded in
//! the Audit Log.

pub mod guard;

use tablr_platform::actor::Actor;

/// A Sensitive Action: a Manager (or the Agency), recently confirmed.
pub(crate) fn require_sensitive(actor: &Actor) -> Result<(), SetupError> {
    if !actor.is_manager() {
        Err(SetupError::Forbidden)
    } else if !actor.confirmed {
        Err(SetupError::NeedsConfirmation)
    } else {
        Ok(())
    }
}
pub mod layout;
pub mod profile;
pub mod rules;
pub mod schedule;
pub mod schema_org;
pub mod text;

/// Why a setup change was refused.
#[derive(Debug, thiserror::Error)]
pub enum SetupError {
    #[error("only a Manager may change the Restaurant's setup")]
    Forbidden,
    #[error("confirm who you are first: this is a Sensitive Action")]
    NeedsConfirmation,
    #[error("{0}")]
    Invalid(String),
    #[error("{0} not found")]
    NotFound(&'static str),
    #[error("the name {0:?} is already used in this Restaurant")]
    NameTaken(String),
    #[error("this would affect {} upcoming Booking(s): change or cancel them first", .0.len())]
    AffectsBookings(Vec<guard::AffectedBooking>),
    #[error(transparent)]
    Database(#[from] sqlx::Error),
}
