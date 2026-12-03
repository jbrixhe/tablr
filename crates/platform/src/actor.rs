//! Who is acting, for which Restaurant (ADR 0004, 0005).
//!
//! Authentication (M3) turns a session into an [`Actor`]; every module receives
//! it, and [`crate::db::Db::begin`] scopes the transaction to its Restaurant.
//! Work that must cross Restaurants goes through [`Privileged`] instead.

use serde::{Deserialize, Serialize};
use uuid::Uuid;

macro_rules! id {
    ($(#[$doc:meta])* $name:ident) => {
        $(#[$doc])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, sqlx::Type)]
        #[sqlx(transparent)]
        pub struct $name(pub Uuid);

        impl $name {
            /// A new, time-ordered id.
            pub fn new() -> Self {
                Self(Uuid::now_v7())
            }
        }

        impl Default for $name {
            fn default() -> Self {
                Self::new()
            }
        }

        impl std::fmt::Display for $name {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                self.0.fmt(f)
            }
        }
    };
}

id!(
    /// A Restaurant.
    RestaurantId
);
id!(
    /// A person with a login: Agency, Manager or Staff.
    PersonId
);
id!(
    /// A Paired Device.
    DeviceId
);

/// A person's role in one Restaurant, from their Membership.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    Manager,
    Staff,
}

/// Who is behind a request.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Who {
    /// A logged-in Manager or Staff member.
    Member { person: PersonId, role: Role },
    /// A Paired Device, acting with Staff rights.
    PairedDevice(DeviceId),
    /// Someone without a login: a Guest through the Booking Widget, Booking
    /// Link or public API.
    Public,
}

/// Someone acting inside exactly one Restaurant.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Actor {
    pub restaurant: RestaurantId,
    pub who: Who,
}

/// A reason to work across Restaurants, bypassing Row-Level Security. Every use
/// is logged; actions inside a Restaurant also go to its Audit Log (M3).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Privileged {
    /// The Agency, e.g. setting up a Restaurant or its cross-Restaurant views.
    Agency { person: PersonId },
    /// A background job such as reminders, anonymisation or the Directory.
    Job { name: &'static str },
}
