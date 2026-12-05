//! Changing a Booking: its date, arrival time, Party Size or Requested Area.
//!
//! A change is checked like a new Booking, ignoring the Booking's own Tables,
//! and may become Pending (from the Approval Threshold) or Full. The Booking
//! keeps its Tables when it stays in the same Seating and they still seat the
//! party; otherwise it gets the smallest fit again. Guests change their own
//! Booking until the Seating starts or the Change Cutoff; Staff any time
//! before an outcome. A Guest cannot turn a Confirmed Booking into a Pending
//! one: such a change is for the Restaurant to make (D3). A refused change
//! leaves the Booking as it was.

use jiff::{
    Timestamp,
    civil::{Date, Time},
    tz::TimeZone,
};
use tablr_availability::{Assignment, Offer};
use tablr_platform::{
    actor::{Actor, Who},
    db::Db,
};
use tablr_restaurants::{
    layout::{AreaId, load_layout, load_restaurant},
    rules,
};

use crate::{
    Booking, BookingError, BookingId, Status, Wanted, channel_of, find_place, hold,
    lifecycle::{self, finish, load, pending_deadline},
    lock_day, settle,
};

/// What to change; `None` keeps the current value.
#[derive(Debug, Clone, Default)]
pub struct Change {
    pub date: Option<Date>,
    /// Wall clock; before 06:00 is the next morning.
    pub arrival: Option<Time>,
    pub party_size: Option<i32>,
    /// `Some(None)` removes the Requested Area.
    pub requested_area: Option<Option<AreaId>>,
}

pub async fn change_booking(
    db: &Db,
    actor: &Actor,
    id: BookingId,
    change: Change,
    now: Timestamp,
) -> Result<Booking, BookingError> {
    let channel = channel_of(actor);
    let mut tx = db.begin(actor).await?;

    // Lock the Booking's day and the day it moves to, earliest first, so two
    // changes in opposite directions cannot wait on each other.
    let current: Option<String> =
        sqlx::query_scalar("SELECT seating_date::text FROM bookings WHERE id = $1")
            .bind(id)
            .fetch_optional(&mut *tx)
            .await?;
    let current_date: Date = current
        .ok_or(BookingError::NotFound)?
        .parse()
        .map_err(|_| BookingError::Invalid("a Booking with an unreadable date".into()))?;
    let new_date = change.date.unwrap_or(current_date);
    let mut days = [current_date, new_date];
    days.sort();
    lock_day(&mut tx, days[0]).await?;
    if days[1] != days[0] {
        lock_day(&mut tx, days[1]).await?;
    }

    let b = load(&mut tx, id, true).await?;
    if !matches!(b.status, Status::Pending | Status::Confirmed) || b.outcome.is_some() {
        return Err(BookingError::NotNow(b.status));
    }
    if actor.who == Who::Public {
        let cutoff = rules::load(&mut tx)
            .await?
            .change_cutoff()
            .unwrap_or_default();
        if now >= b.seating.starts - cutoff {
            return Err(BookingError::TooLateToChange);
        }
    }

    let restaurant = load_restaurant(&mut tx).await?;
    let tz = TimeZone::get(&restaurant.time_zone)
        .map_err(|_| BookingError::Invalid("the Restaurant's time zone is unknown".into()))?;
    let wanted = Wanted {
        channel,
        date: new_date,
        arrival: change
            .arrival
            .unwrap_or_else(|| b.arrival_at.to_zoned_datetime(tz).time()),
        party_size: change.party_size.unwrap_or(b.party_size),
        area: change.requested_area.unwrap_or(b.requested_area),
    };
    let place = find_place(&mut tx, &wanted, Some(id), now).await?;

    // Same Seating, and the current Tables still seat the party (in the
    // Requested Area, if one is set): keep them rather than move the Guest.
    let offer = match keep_tables(&mut tx, &b, &place.seating.starts, &wanted).await? {
        Some(assignment) => match place.offer {
            Offer::Tables { needs_approval, .. } => Offer::Tables {
                assignment,
                needs_approval,
            },
            _ => Offer::Tables {
                assignment,
                needs_approval: false,
            },
        },
        None => place.offer,
    };
    let (status, assignment) = settle(offer, channel, false)?;
    if b.status == Status::Confirmed && status == Status::Pending {
        // Pending could end in a decline, losing the Booking the Guest has.
        return Err(BookingError::NeedsApproval);
    }
    let expires_at =
        (status == Status::Pending).then(|| pending_deadline(now, place.seating.starts));

    sqlx::query("DELETE FROM booking_holds WHERE booking_id = $1")
        .bind(id)
        .execute(&mut *tx)
        .await?;
    sqlx::query(
        "UPDATE bookings SET seating_date = $2::date, seating_starts = $3::timestamptz,
            seating_ends = $4::timestamptz, seating_name = $5, arrival_at = $6::timestamptz,
            party_size = $7, requested_area_id = $8, combination_id = $9, status = $10,
            expires_at = $11::timestamptz, status_changed_at = $12::timestamptz
         WHERE id = $1",
    )
    .bind(id)
    .bind(place.seating.date.to_string())
    .bind(place.seating.starts.to_string())
    .bind(place.seating.ends.to_string())
    .bind(sqlx::types::Json(&place.seating.name))
    .bind(place.arrival_at.to_string())
    .bind(wanted.party_size)
    .bind(wanted.area)
    .bind(assignment.as_ref().and_then(|a| a.combination))
    .bind(match status {
        Status::Pending => "pending",
        _ => "confirmed",
    })
    .bind(expires_at.map(|t| t.to_string()))
    .bind(now.to_string())
    .execute(&mut *tx)
    .await?;
    let tables = assignment.map(|a| a.tables).unwrap_or_default();
    hold(&mut tx, id, &tables, &place.seating)
        .await
        .map_err(lifecycle::taken)?;
    finish(tx, actor, "booking.changed", id).await
}

/// The Booking's current Tables, if it stays in the Seating starting at
/// `starts` and they still seat the party in the wanted Area.
async fn keep_tables(
    tx: &mut tablr_platform::db::Tx,
    b: &Booking,
    starts: &Timestamp,
    wanted: &Wanted,
) -> Result<Option<Assignment>, BookingError> {
    if b.tables.is_empty() || b.seating.starts != *starts {
        return Ok(None);
    }
    let layout = load_layout(tx).await?;
    let (sizes, area) = match b.combination {
        Some(c) => match layout.combinations.iter().find(|x| x.id == c) {
            Some(c) => (c.party_sizes, c.area),
            None => return Ok(None),
        },
        None => match layout
            .tables
            .iter()
            .find(|t| Some(&t.id) == b.tables.first())
        {
            Some(t) if b.tables.len() == 1 => (t.party_sizes, t.area),
            _ => return Ok(None),
        },
    };
    let in_area = wanted.area.is_none_or(|a| a == area);
    Ok(
        (sizes.seats(wanted.party_size) && in_area).then(|| Assignment {
            combination: b.combination,
            tables: b.tables.clone(),
        }),
    )
}
