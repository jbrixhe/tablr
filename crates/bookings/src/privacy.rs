//! Keeping Guests' personal data no longer than needed (M8): Booking notes
//! go 30 days after the visit, with the Booking's private link; a Guest is
//! anonymised once their last Booking is older than the Restaurant's
//! retention period (24 months unless it chose otherwise), or at once when
//! a Manager deletes them at their request.
//!
//! Anonymising keeps the Bookings, so the Restaurant's history and counts
//! stay right, but nothing in them says who the Guest was.

use jiff::Timestamp;
use serde_json::json;
use tablr_guests::GuestId;
use tablr_platform::{
    actor::{Actor, Privileged, RestaurantId},
    audit,
    db::{Db, Tx},
};

use crate::{BookingError, BookingId};

/// How long after the Seating a Booking's note and private link are kept.
pub const NOTES_KEPT_FOR_DAYS: i32 = 30;

/// What an anonymised Guest is called.
pub const ANONYMOUS: &str = "—";

/// Erases the notes and private links of Bookings whose Seating ended
/// [`NOTES_KEPT_FOR_DAYS`] ago or more. Returns how many Bookings.
pub async fn erase_old_notes(db: &Db, now: Timestamp) -> Result<u64, BookingError> {
    let mut tx = db
        .begin_privileged(&Privileged::Job {
            name: "erase old booking notes",
        })
        .await?;
    let cutoff = format!("{NOTES_KEPT_FOR_DAYS} days");
    let links = sqlx::query(
        "DELETE FROM manage_links l USING bookings b
         WHERE b.id = l.booking_id AND b.seating_ends < $1::timestamptz - $2::interval",
    )
    .bind(now.to_string())
    .bind(&cutoff)
    .execute(&mut *tx)
    .await?
    .rows_affected();
    let notes = sqlx::query(
        "UPDATE bookings SET note = NULL
         WHERE note IS NOT NULL AND seating_ends < $1::timestamptz - $2::interval",
    )
    .bind(now.to_string())
    .bind(&cutoff)
    .execute(&mut *tx)
    .await?
    .rows_affected();
    tx.commit().await?;
    Ok(notes.max(links))
}

/// Anonymises, in every Restaurant, the Guests whose last Booking (or whose
/// record, without any) is older than the Restaurant's retention period.
/// Returns how many.
pub async fn anonymise_lapsed(db: &Db, now: Timestamp) -> Result<u64, BookingError> {
    let mut tx = db
        .begin_privileged(&Privileged::Job {
            name: "anonymise lapsed guests",
        })
        .await?;
    let lapsed: Vec<(RestaurantId, GuestId)> = sqlx::query_as(
        "SELECT g.restaurant_id, g.id
         FROM guests g
         JOIN restaurants r ON r.id = g.restaurant_id
         WHERE g.anonymised_at IS NULL
           AND g.created_at < $1::timestamptz - make_interval(months => r.guest_retention_months)
           AND NOT EXISTS (
               SELECT 1 FROM bookings b
               WHERE b.guest_id = g.id
                 AND b.seating_starts >= $1::timestamptz
                     - make_interval(months => r.guest_retention_months))
         ORDER BY g.restaurant_id",
    )
    .bind(now.to_string())
    .fetch_all(&mut *tx)
    .await?;
    let mut by_restaurant: Vec<(RestaurantId, Vec<GuestId>)> = vec![];
    for (restaurant, guest) in lapsed {
        match by_restaurant.last_mut() {
            Some((r, guests)) if *r == restaurant => guests.push(guest),
            _ => by_restaurant.push((restaurant, vec![guest])),
        }
    }
    let mut count = 0;
    for (restaurant, guests) in by_restaurant {
        anonymise(&mut tx, &guests, now).await?;
        audit::record_by_tablr(
            &mut tx,
            restaurant,
            "guests.anonymised",
            json!({ "count": guests.len() }),
        )
        .await?;
        count += guests.len() as u64;
    }
    tx.commit().await?;
    Ok(count)
}

/// Deletes a Guest at their request: anonymises them at once. A Sensitive
/// Action. Refused while they have Bookings to come: cancel those first.
pub async fn erase_guest(
    db: &Db,
    actor: &Actor,
    id: GuestId,
    now: Timestamp,
) -> Result<(), BookingError> {
    if !actor.is_manager() {
        return Err(BookingError::Forbidden);
    }
    if !actor.confirmed {
        return Err(BookingError::NeedsConfirmation);
    }
    let mut tx = db.begin(actor).await?;
    let found: Option<Option<Timestamp>> = sqlx::query_scalar::<_, Option<String>>(
        "SELECT anonymised_at::text FROM guests WHERE id = $1 FOR UPDATE",
    )
    .bind(id)
    .fetch_optional(&mut *tx)
    .await?
    .map(|t| t.and_then(|t| t.parse().ok()));
    match found {
        None => return Err(BookingError::NotFound),
        Some(Some(_)) => return Ok(()),
        Some(None) => {}
    }
    let upcoming: Vec<BookingId> = sqlx::query_scalar(
        "SELECT id FROM bookings
         WHERE guest_id = $1 AND seating_ends > $2::timestamptz
           AND status IN ('unverified', 'pending', 'confirmed')",
    )
    .bind(id)
    .bind(now.to_string())
    .fetch_all(&mut *tx)
    .await?;
    if !upcoming.is_empty() {
        return Err(BookingError::Invalid(format!(
            "this Guest has {} Booking(s) to come: cancel them first",
            upcoming.len()
        )));
    }
    anonymise(&mut tx, &[id], now).await?;
    audit::record(&mut tx, actor, "guest.erased", json!({ "guest": id })).await?;
    tx.commit().await?;
    Ok(())
}

/// Removes who the Guests were from their record and their Bookings.
async fn anonymise(tx: &mut Tx, guests: &[GuestId], now: Timestamp) -> Result<(), BookingError> {
    sqlx::query(
        "UPDATE guests SET name = $2, email = NULL, phone = NULL, note = NULL,
            language = NULL, anonymised_at = $3::timestamptz
         WHERE id = ANY ($1)",
    )
    .bind(guests)
    .bind(ANONYMOUS)
    .bind(now.to_string())
    .execute(&mut **tx)
    .await?;
    sqlx::query(
        "DELETE FROM manage_links
         WHERE booking_id IN (SELECT id FROM bookings WHERE guest_id = ANY ($1))",
    )
    .bind(guests)
    .execute(&mut **tx)
    .await?;
    sqlx::query(
        "UPDATE bookings SET contact_name = NULL, contact_phone = NULL,
            contact_email = NULL, note = NULL
         WHERE guest_id = ANY ($1)",
    )
    .bind(guests)
    .execute(&mut **tx)
    .await?;
    Ok(())
}
