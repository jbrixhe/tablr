//! Who is acting, for which Restaurant (ADR 0004, 0005).
//!
//! Authentication (M3) turns a session into an [`Actor`]; every module receives
//! it, and [`crate::db::Db::begin`] scopes the transaction to its Restaurant.
//! Work that must cross Restaurants goes through [`Privileged`] instead.

use crate::id;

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
    /// The Agency, acting inside a Restaurant with a Manager's rights; all it
    /// does there goes to the Audit Log.
    Agency { person: PersonId },
    /// Someone without a login: a Guest through the Booking Widget, Booking
    /// Link or public API.
    Public,
}

/// Someone acting inside exactly one Restaurant.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Actor {
    pub restaurant: RestaurantId,
    pub who: Who,
    /// Whether they confirmed who they are recently enough for a Sensitive
    /// Action (ADR 0006). Tablr's own tools (seed, demo) are.
    pub confirmed: bool,
}

impl Actor {
    /// Whether this Actor may change the Restaurant's setup: Tables, Table
    /// Combinations, Areas, Weekly Schedule and booking rules.
    pub fn is_manager(&self) -> bool {
        matches!(
            self.who,
            Who::Member {
                role: Role::Manager,
                ..
            } | Who::Agency { .. }
        )
    }

    /// Whether this Actor may make a Sensitive Action now: a Manager (or the
    /// Agency) who confirmed who they are recently.
    pub fn may_make_sensitive_change(&self) -> bool {
        self.is_manager() && self.confirmed
    }

    /// Whether this Actor has Staff rights: anyone but the public.
    pub fn is_staff(&self) -> bool {
        !matches!(self.who, Who::Public)
    }

    /// The person behind this Actor, if any.
    pub fn person(&self) -> Option<PersonId> {
        match self.who {
            Who::Member { person, .. } | Who::Agency { person } => Some(person),
            Who::PairedDevice(_) | Who::Public => None,
        }
    }
}

/// A reason to work across Restaurants, bypassing Row-Level Security. Every use
/// is logged; actions inside a Restaurant also go to its Audit Log (M3).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Privileged {
    /// The Agency, e.g. setting up a Restaurant or its cross-Restaurant views.
    Agency { person: PersonId },
    /// A background job such as reminders, anonymisation or the Directory.
    Job { name: &'static str },
    /// Logging a person in: finding them and their Memberships.
    Login,
    /// Turning Booking events into emails and sending them, every few seconds.
    Outbox,
}
