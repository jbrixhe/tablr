//! A Booking's life after it is made: Staff confirm, decline or cancel it and
//! record Arrived or No-show; Guests confirm an AI Assistant's Booking by
//! email or cancel their own; Unverified and Pending Bookings that wait too
//! long end on their own.
//!
//! A Booking that stops being active (Cancelled, Declined, Expired) frees its
//! Tables at once, and so does a No-show (Q79).

use jiff::Timestamp;
use sqlx::types::Json;
use tablr_guests::GuestId;
use tablr_platform::{
    actor::{Actor, Privileged, Who},
    audit,
    db::{Db, Tx},
};
use tablr_restaurants::{
    layout::{AreaId, CombinationId, TableId, load_layout},
    rules,
    text::Translated,
};

use crate::{
    BookedSeating, Booking, BookingError, BookingId, Outcome, PENDING_AT_LEAST, PENDING_FOR,
    PENDING_UNTIL_BEFORE_SEATING, Status,
    events::{self, By, Event},
    from_micros, lock_day,
};

/// The Booking `id`, as the Actor's Restaurant has it.
pub async fn booking(db: &Db, actor: &Actor, id: BookingId) -> Result<Booking, BookingError> {
    let mut tx = db.begin(actor).await?;
    let b = load(&mut tx, id, false).await?;
    tx.commit().await?;
    Ok(b)
}

/// Confirms a Pending Booking. A party too large for any Table has none yet:
/// Staff give it `tables` now. Staff only.
pub async fn confirm(
    db: &Db,
    actor: &Actor,
    id: BookingId,
    tables: Option<Vec<TableId>>,
    now: Timestamp,
) -> Result<Booking, BookingError> {
    require_staff(actor)?;
    let mut tx = begin_locked(db, actor, id).await?;
    let b = load(&mut tx, id, true).await?;
    if b.status != Status::Pending {
        return Err(BookingError::NotNow(b.status));
    }
    match (b.tables.is_empty(), tables) {
        (true, None) => {
            return Err(BookingError::Invalid(
                "this party has no Tables yet: choose them to confirm it".into(),
            ));
        }
        (true, Some(tables)) => give_tables(&mut tx, &b, &tables).await?,
        (false, None) => {}
        (false, Some(_)) => {
            return Err(BookingError::Invalid(
                "this Booking already has its Tables".into(),
            ));
        }
    }
    set_status(&mut tx, id, Status::Confirmed, None, now).await?;
    finish(tx, actor, "booking.confirmed", id).await
}

/// Declines a Pending Booking and frees its Tables. Staff only.
pub async fn decline(
    db: &Db,
    actor: &Actor,
    id: BookingId,
    now: Timestamp,
) -> Result<Booking, BookingError> {
    require_staff(actor)?;
    let mut tx = begin_locked(db, actor, id).await?;
    let b = load(&mut tx, id, true).await?;
    if b.status != Status::Pending {
        return Err(BookingError::NotNow(b.status));
    }
    set_status(&mut tx, id, Status::Declined, None, now).await?;
    release(&mut tx, id).await?;
    finish(tx, actor, "booking.declined", id).await
}

/// Cancels a Booking and frees its Tables. Staff may cancel any active
/// Booking without an outcome; a Guest only before the Seating starts and
/// before the Change Cutoff, if the Restaurant set one.
///
/// A Guest is the public Actor here: proving the Booking is theirs (a link
/// in their email) arrives with the Booking Widget in M4.
pub async fn cancel(
    db: &Db,
    actor: &Actor,
    id: BookingId,
    now: Timestamp,
) -> Result<Booking, BookingError> {
    let mut tx = begin_locked(db, actor, id).await?;
    let b = load(&mut tx, id, true).await?;
    if !b.status.is_active() || b.outcome.is_some() {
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
    set_status(&mut tx, id, Status::Cancelled, None, now).await?;
    release(&mut tx, id).await?;
    finish(tx, actor, "booking.cancelled", id).await
}

/// Moves an active Booking to other Tables of its Seating, e.g. to put two
/// parties together or a Guest by the window. The Tables must together seat
/// the party and be free. Staff only; the Guest is not told (where they sit
/// is the Restaurant's business).
pub async fn move_tables(
    db: &Db,
    actor: &Actor,
    id: BookingId,
    tables: Vec<TableId>,
    now: Timestamp,
) -> Result<Booking, BookingError> {
    require_staff(actor)?;
    let mut tx = begin_locked(db, actor, id).await?;
    let b = load(&mut tx, id, true).await?;
    if !b.status.is_active() || b.outcome == Some(Outcome::NoShow) || b.seating.ends <= now {
        return Err(BookingError::NotNow(b.status));
    }
    // Replaced, as a change of Seating replaces them: the Booking's Tables
    // are the new ones.
    sqlx::query("DELETE FROM booking_holds WHERE booking_id = $1")
        .bind(id)
        .execute(&mut *tx)
        .await?;
    give_tables(&mut tx, &b, &tables).await?;
    // Chosen by hand: no longer one of the Restaurant's Table Combinations.
    sqlx::query("UPDATE bookings SET combination_id = NULL WHERE id = $1")
        .bind(id)
        .execute(&mut *tx)
        .await?;
    finish(tx, actor, "booking.tables_moved", id).await
}

/// The Guest confirms an AI Assistant's Booking from the email: it becomes
/// Confirmed, or Pending if the party needs Staff approval. Too late, and it
/// is Expired instead.
pub async fn verify(
    db: &Db,
    actor: &Actor,
    id: BookingId,
    now: Timestamp,
) -> Result<Booking, BookingError> {
    let mut tx = begin_locked(db, actor, id).await?;
    let b = load(&mut tx, id, true).await?;
    if b.status != Status::Unverified {
        return Err(BookingError::NotNow(b.status));
    }
    if b.expires_at.is_some_and(|at| at <= now) {
        set_status(&mut tx, id, Status::Expired, None, now).await?;
        release(&mut tx, id).await?;
        events::record(&mut tx, Event::Expired, By::Tablr, id).await?;
        tx.commit().await?;
        return Err(BookingError::NotNow(Status::Expired));
    }
    let rules = rules::load(&mut tx).await?;
    if rules.needs_approval(b.party_size) {
        let deadline = pending_deadline(now, b.seating.starts);
        set_status(&mut tx, id, Status::Pending, Some(deadline), now).await?;
    } else {
        set_status(&mut tx, id, Status::Confirmed, None, now).await?;
    }
    finish(tx, actor, "booking.verified", id).await
}

/// Records what happened on the night, or clears it (`None`). Staff only,
/// from the start of the Seating, on a Confirmed Booking.
///
/// A No-show frees the Tables at once (Q79). Changing it back to Arrived (or
/// clearing it) holds them again, which fails if they have been given away.
pub async fn record_outcome(
    db: &Db,
    actor: &Actor,
    id: BookingId,
    outcome: Option<Outcome>,
    now: Timestamp,
) -> Result<Booking, BookingError> {
    require_staff(actor)?;
    let mut tx = begin_locked(db, actor, id).await?;
    let b = load(&mut tx, id, true).await?;
    if b.status != Status::Confirmed {
        return Err(BookingError::NotNow(b.status));
    }
    if now < b.seating.starts {
        return Err(BookingError::Invalid(
            "the Seating has not started yet".into(),
        ));
    }
    sqlx::query(
        "UPDATE bookings SET outcome = $2, status_changed_at = $3::timestamptz WHERE id = $1",
    )
    .bind(id)
    .bind(outcome.map(Outcome::as_str))
    .bind(now.to_string())
    .execute(&mut *tx)
    .await?;
    match outcome {
        Some(Outcome::NoShow) => release(&mut tx, id).await?,
        _ => {
            sqlx::query(
                "UPDATE booking_holds SET active = true WHERE booking_id = $1 AND NOT active",
            )
            .bind(id)
            .execute(&mut *tx)
            .await
            .map_err(taken)?;
        }
    }
    finish(tx, actor, "booking.outcome_recorded", id).await
}

/// Cancels every active Booking of one Seating (the Seating of `date` that
/// starts at `starts`), for example before closing it, and frees their
/// Tables. Returns the Bookings cancelled, so their Guests can be told.
/// Staff only.
pub async fn cancel_seating(
    db: &Db,
    actor: &Actor,
    date: jiff::civil::Date,
    starts: Timestamp,
    now: Timestamp,
) -> Result<Vec<BookingId>, BookingError> {
    require_staff(actor)?;
    let mut tx = db.begin(actor).await?;
    lock_day(&mut tx, date).await?;
    let ids: Vec<BookingId> = sqlx::query_scalar(
        "UPDATE bookings
         SET status = 'cancelled', expires_at = NULL, status_changed_at = $3::timestamptz
         WHERE seating_date = $1::date AND seating_starts = $2::timestamptz
           AND status IN ('unverified', 'pending', 'confirmed') AND outcome IS NULL
         RETURNING id",
    )
    .bind(date.to_string())
    .bind(starts.to_string())
    .bind(now.to_string())
    .fetch_all(&mut *tx)
    .await?;
    sqlx::query("UPDATE booking_holds SET active = false WHERE booking_id = ANY($1) AND active")
        .bind(&ids)
        .execute(&mut *tx)
        .await?;
    for id in &ids {
        events::record(&mut tx, Event::Cancelled, By::of(actor), *id).await?;
    }
    audit::record(
        &mut tx,
        actor,
        "seating.cancelled",
        serde_json::json!({ "date": date, "starts": starts, "bookings": ids.len() }),
    )
    .await?;
    tx.commit().await?;
    Ok(ids)
}

/// What [`expire_due`] ended.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Ended {
    /// Unverified Bookings the Guest did not confirm in time.
    pub expired: u64,
    /// Pending Bookings Staff did not answer in time.
    pub declined: u64,
}

/// Ends, across Restaurants, every Unverified Booking whose time is up
/// (Expired) and every Pending Booking Staff did not answer (Declined), and
/// frees their Tables. Run every minute by the server.
pub async fn expire_due(db: &Db, job: &Privileged, now: Timestamp) -> Result<Ended, BookingError> {
    let mut tx = db.begin_privileged(job).await?;
    let ended: Vec<(uuid::Uuid, String)> = sqlx::query_as(
        "UPDATE bookings
         SET status = CASE status WHEN 'unverified' THEN 'expired' ELSE 'declined' END,
             expires_at = NULL,
             status_changed_at = $1::timestamptz
         WHERE status IN ('unverified', 'pending') AND expires_at <= $1::timestamptz
         RETURNING id, status",
    )
    .bind(now.to_string())
    .fetch_all(&mut *tx)
    .await?;
    let ids: Vec<uuid::Uuid> = ended.iter().map(|(id, _)| *id).collect();
    sqlx::query("UPDATE booking_holds SET active = false WHERE booking_id = ANY($1) AND active")
        .bind(&ids)
        .execute(&mut *tx)
        .await?;
    // Across Restaurants: the events take each Booking's own.
    sqlx::query(
        "INSERT INTO booking_events (id, restaurant_id, booking_id, kind, by, status)
         SELECT ids.event, b.restaurant_id, b.id, b.status, 'tablr', b.status
         FROM unnest($1::uuid[], $2::uuid[]) AS ids (booking, event)
         JOIN bookings b ON b.id = ids.booking",
    )
    .bind(&ids)
    .bind(
        ids.iter()
            .map(|_| events::EventId::new().0)
            .collect::<Vec<_>>(),
    )
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(Ended {
        expired: ended.iter().filter(|(_, s)| s == "expired").count() as u64,
        declined: ended.iter().filter(|(_, s)| s == "declined").count() as u64,
    })
}

/// When a Pending Booking made `now` is declined automatically.
pub(crate) fn pending_deadline(now: Timestamp, seating_starts: Timestamp) -> Timestamp {
    (now + PENDING_FOR)
        .min(seating_starts - PENDING_UNTIL_BEFORE_SEATING)
        .max(now + PENDING_AT_LEAST)
}

pub(crate) fn require_staff(actor: &Actor) -> Result<(), BookingError> {
    match actor.who {
        Who::Member { .. } | Who::PairedDevice(_) | Who::Agency { .. } => Ok(()),
        Who::Public => Err(BookingError::Forbidden),
    }
}

/// A transaction holding the lock on the Booking's day, so changes to holds
/// never race with new Bookings for the same Tables.
pub(crate) async fn begin_locked(
    db: &Db,
    actor: &Actor,
    id: BookingId,
) -> Result<Tx, BookingError> {
    let mut tx = db.begin(actor).await?;
    let date: Option<String> =
        sqlx::query_scalar("SELECT seating_date::text FROM bookings WHERE id = $1")
            .bind(id)
            .fetch_optional(&mut *tx)
            .await?;
    let date = date
        .ok_or(BookingError::NotFound)?
        .parse()
        .map_err(|_| BookingError::Invalid("a Booking with an unreadable date".into()))?;
    lock_day(&mut tx, date).await?;
    Ok(tx)
}

type Row = (
    String,
    Option<GuestId>,
    Option<AreaId>,
    Json<Translated>,
    String,
    i64,
    i64,
    i64,
    i32,
    Option<CombinationId>,
    Option<i64>,
    Option<String>,
);

/// The Booking with its Tables (held or freed), optionally locking its row.
pub(crate) async fn load(
    tx: &mut Tx,
    id: BookingId,
    for_update: bool,
) -> Result<Booking, BookingError> {
    let row: Option<Row> = sqlx::query_as(&format!(
        "SELECT status, guest_id, requested_area_id, seating_name, seating_date::text,
                (extract(epoch FROM seating_starts) * 1000000)::int8,
                (extract(epoch FROM seating_ends) * 1000000)::int8,
                (extract(epoch FROM arrival_at) * 1000000)::int8,
                party_size, combination_id,
                (extract(epoch FROM expires_at) * 1000000)::int8,
                outcome
         FROM bookings WHERE id = $1{}",
        if for_update { " FOR UPDATE" } else { "" }
    ))
    .bind(id)
    .fetch_optional(&mut **tx)
    .await?;
    let (
        status,
        guest,
        requested_area,
        Json(name),
        date,
        starts,
        ends,
        arrival,
        party_size,
        combination,
        expires,
        outcome,
    ) = row.ok_or(BookingError::NotFound)?;
    let tables: Vec<TableId> = sqlx::query_scalar(
        "SELECT h.table_id FROM booking_holds h JOIN tables t ON t.id = h.table_id
         WHERE h.booking_id = $1 ORDER BY t.name",
    )
    .bind(id)
    .fetch_all(&mut **tx)
    .await?;
    let unreadable = || BookingError::Invalid("an unreadable Booking".into());
    Ok(Booking {
        id,
        status: Status::parse(&status).ok_or_else(unreadable)?,
        guest,
        seating: BookedSeating {
            name,
            date: date.parse().map_err(|_| unreadable())?,
            starts: from_micros(starts)?,
            ends: from_micros(ends)?,
        },
        arrival_at: from_micros(arrival)?,
        party_size,
        requested_area,
        tables,
        combination,
        expires_at: expires.map(from_micros).transpose()?,
        outcome: outcome
            .map(|o| Outcome::parse(&o).ok_or_else(unreadable))
            .transpose()?,
    })
}

pub(crate) async fn set_status(
    tx: &mut Tx,
    id: BookingId,
    status: Status,
    expires_at: Option<Timestamp>,
    now: Timestamp,
) -> Result<(), BookingError> {
    sqlx::query(
        "UPDATE bookings SET status = $2, expires_at = $3::timestamptz,
            status_changed_at = $4::timestamptz
         WHERE id = $1",
    )
    .bind(id)
    .bind(status.as_str())
    .bind(expires_at.map(|t| t.to_string()))
    .bind(now.to_string())
    .execute(&mut **tx)
    .await?;
    Ok(())
}

/// Frees the Booking's Tables; the holds stay as a record of which they were.
async fn release(tx: &mut Tx, id: BookingId) -> Result<(), BookingError> {
    sqlx::query("UPDATE booking_holds SET active = false WHERE booking_id = $1 AND active")
        .bind(id)
        .execute(&mut **tx)
        .await?;
    Ok(())
}

/// Holds `tables` for a Pending Booking that had none: they must be Tables of
/// the Restaurant, together seat the party, and be free in the Seating.
async fn give_tables(tx: &mut Tx, b: &Booking, tables: &[TableId]) -> Result<(), BookingError> {
    let layout = load_layout(tx).await?;
    let mut seats = 0;
    for (i, id) in tables.iter().enumerate() {
        let table = layout
            .tables
            .iter()
            .find(|t| t.id == *id)
            .ok_or_else(|| BookingError::Invalid("an unknown Table".into()))?;
        if tables[..i].contains(id) {
            return Err(BookingError::Invalid(format!(
                "{} is chosen twice",
                table.name
            )));
        }
        seats += table.party_sizes.max;
    }
    if tables.is_empty() || seats < b.party_size {
        return Err(BookingError::Invalid(format!(
            "those Tables seat {seats}, the party is {}",
            b.party_size
        )));
    }
    for table in tables {
        sqlx::query(
            "INSERT INTO booking_holds (restaurant_id, booking_id, table_id, hold_period)
             VALUES (current_restaurant_id(), $1, $2,
                     tstzrange($3::timestamptz, $4::timestamptz, '[)'))",
        )
        .bind(b.id)
        .bind(table)
        .bind(b.seating.starts.to_string())
        .bind(b.seating.ends.to_string())
        .execute(&mut **tx)
        .await
        .map_err(taken)?;
    }
    Ok(())
}

/// A hold refused because the Table is held by another Booking.
pub(crate) fn taken(e: sqlx::Error) -> BookingError {
    match BookingError::from(e) {
        BookingError::Full => BookingError::TablesTaken,
        other => other,
    }
}

/// Commits a change to Booking `id` and returns it as it now is. What the
/// Agency does in a Restaurant goes to its Audit Log as `action`.
pub(crate) async fn finish(
    mut tx: Tx,
    actor: &Actor,
    action: &str,
    id: BookingId,
) -> Result<Booking, BookingError> {
    by_agency(&mut tx, actor, action, id).await?;
    let event = match action {
        "booking.confirmed" => Some(Event::Confirmed),
        "booking.declined" => Some(Event::Declined),
        "booking.cancelled" => Some(Event::Cancelled),
        "booking.verified" => Some(Event::Verified),
        "booking.changed" => Some(Event::Changed),
        _ => None,
    };
    if let Some(event) = event {
        events::record(&mut tx, event, By::of(actor), id).await?;
    }
    let b = load(&mut tx, id, false).await?;
    tx.commit().await?;
    Ok(b)
}

/// Records `action` on Booking `id` in the Audit Log if the Agency did it.
pub(crate) async fn by_agency(
    tx: &mut Tx,
    actor: &Actor,
    action: &str,
    id: BookingId,
) -> Result<(), BookingError> {
    if matches!(actor.who, Who::Agency { .. }) {
        audit::record(tx, actor, action, serde_json::json!({ "booking": id })).await?;
    }
    Ok(())
}
