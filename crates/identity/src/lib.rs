//! Logins through Rauthy (ADR 0006), Tablr's own sessions, Memberships,
//! Paired Devices, Sensitive Action re-confirmation and the Audit Log.

pub mod accounts;
pub mod audit;
pub mod devices;
pub mod login;
pub mod memberships;
pub mod sessions;
pub mod turnstile;

use tablr_platform::actor::Role;

#[derive(Debug, thiserror::Error)]
pub enum IdentityError {
    #[error("not allowed")]
    Forbidden,
    #[error("confirm who you are first: this is a Sensitive Action")]
    NeedsConfirmation,
    #[error("{0}")]
    Invalid(String),
    #[error("{0} not found")]
    NotFound(&'static str),
    #[error("a Restaurant keeps at least one Manager")]
    LastManager,
    #[error(transparent)]
    Database(#[from] sqlx::Error),
}

pub(crate) fn role_name(role: Role) -> &'static str {
    match role {
        Role::Manager => "manager",
        Role::Staff => "staff",
    }
}

pub(crate) fn parse_role(s: &str) -> Result<Role, IdentityError> {
    match s {
        "manager" => Ok(Role::Manager),
        "staff" => Ok(Role::Staff),
        other => Err(IdentityError::Invalid(format!("unknown role {other:?}"))),
    }
}
