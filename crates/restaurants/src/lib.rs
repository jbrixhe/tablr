//! Restaurant setup: Areas, Tables, Table Combinations, Seatings, the Weekly Schedule and Schedule Exceptions, booking rules (Booking Window, Minimum Notice, Change Cutoff, Approval Threshold) and the Restaurant Profile.
//!
//! Every function takes the [`Actor`](tablr_platform::actor::Actor) it acts
//! for; most changes need a Manager (Staff may add Schedule Exceptions).
//! HTTP endpoints arrive in M3.

pub mod guard;
pub mod layout;
pub mod profile;
pub mod rules;
pub mod schedule;
pub mod text;

/// Why a setup change was refused.
#[derive(Debug, thiserror::Error)]
pub enum SetupError {
    #[error("only a Manager may change the Restaurant's setup")]
    Forbidden,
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
