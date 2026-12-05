//! The outbox: what happens to a Booking, written in the transaction that
//! does it, for the notifications job to tell the Guest and the Restaurant.
//! Nothing here sends anything; nothing is told about a change that rolls back.

use tablr_platform::{
    actor::{Actor, Who},
    db::Tx,
    id,
};

use crate::{BookingId, manage::ManageToken};

id!(
    /// An entry in the outbox of Booking events.
    EventId
);

/// What happened to a Booking.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Event {
    Created,
    /// The Guest confirmed an AI Assistant's Booking from the email.
    Verified,
    /// Staff confirmed a Pending Booking.
    Confirmed,
    Declined,
    Cancelled,
    Changed,
    /// An AI Assistant's Booking the Guest did not confirm in time.
    Expired,
}

impl Event {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Created => "created",
            Self::Verified => "verified",
            Self::Confirmed => "confirmed",
            Self::Declined => "declined",
            Self::Cancelled => "cancelled",
            Self::Changed => "changed",
            Self::Expired => "expired",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        Some(match s {
            "created" => Self::Created,
            "verified" => Self::Verified,
            "confirmed" => Self::Confirmed,
            "declined" => Self::Declined,
            "cancelled" => Self::Cancelled,
            "changed" => Self::Changed,
            "expired" => Self::Expired,
            _ => return None,
        })
    }
}

/// Who made it happen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum By {
    Guest,
    /// Staff or the Agency.
    Staff,
    /// Tablr itself, e.g. a Pending Booking nobody answered.
    Tablr,
}

impl By {
    pub fn of(actor: &Actor) -> Self {
        match actor.who {
            Who::Public => Self::Guest,
            Who::Member { .. } | Who::PairedDevice(_) | Who::Agency { .. } => Self::Staff,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Guest => "guest",
            Self::Staff => "staff",
            Self::Tablr => "tablr",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        Some(match s {
            "guest" => Self::Guest,
            "staff" => Self::Staff,
            "tablr" => Self::Tablr,
            _ => return None,
        })
    }
}

/// Adds `event` on Booking `id` to the outbox of the transaction's Restaurant.
pub(crate) async fn record(
    tx: &mut Tx,
    event: Event,
    by: By,
    id: BookingId,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO booking_events (id, restaurant_id, booking_id, kind, by, status)
         SELECT $1, current_restaurant_id(), $2, $3, $4, status FROM bookings WHERE id = $2",
    )
    .bind(EventId::new())
    .bind(id)
    .bind(event.as_str())
    .bind(by.as_str())
    .execute(&mut **tx)
    .await?;
    if event == Event::Cancelled {
        sqlx::query("UPDATE bookings SET cancelled_by = $2 WHERE id = $1")
            .bind(id)
            .bind(by.as_str())
            .execute(&mut **tx)
            .await?;
    }
    Ok(())
}

/// Keeps the Manage Link's token, and the name and email address given for
/// this Booking, where only the notifications job reads them.
pub(crate) async fn keep_link(
    tx: &mut Tx,
    id: BookingId,
    token: &ManageToken,
    name: &str,
    email: Option<&str>,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO manage_links (booking_id, restaurant_id, token, name, email)
         VALUES ($1, current_restaurant_id(), $2, $3, $4)",
    )
    .bind(id)
    .bind(token.as_str())
    .bind(name)
    .bind(email)
    .execute(&mut **tx)
    .await?;
    Ok(())
}
