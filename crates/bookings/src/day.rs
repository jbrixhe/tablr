//! A day's Bookings as Staff see them: each with who booked and how, for the
//! Staff app's day view.

use jiff::civil::Date;
use tablr_platform::{
    actor::Actor,
    db::{Db, Tx},
};

use crate::{
    Booking, BookingError, BookingId,
    lifecycle::{load, require_staff},
};

/// A Booking with who booked it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DayBooking {
    pub booking: Booking,
    /// The name given for the Booking; none for a walk-in without details.
    pub name: Option<String>,
    pub phone: Option<String>,
    pub email: Option<String>,
    pub note: Option<String>,
    /// `online`, `ai_assistant` or `staff`.
    pub channel: String,
    pub language: String,
}

/// Every Booking of the Restaurant's `date` (Cancelled and Declined too), by
/// Seating and arrival. Staff only.
pub async fn bookings_on(
    db: &Db,
    actor: &Actor,
    date: Date,
) -> Result<Vec<DayBooking>, BookingError> {
    require_staff(actor)?;
    let mut tx = db.begin(actor).await?;
    let day = read(&mut tx, Some(date), None).await?;
    tx.commit().await?;
    Ok(day)
}

/// One Booking as the day view shows it. Staff only.
pub async fn day_booking(
    db: &Db,
    actor: &Actor,
    id: BookingId,
) -> Result<DayBooking, BookingError> {
    require_staff(actor)?;
    let mut tx = db.begin(actor).await?;
    let mut found = read(&mut tx, None, Some(id)).await?;
    tx.commit().await?;
    found.pop().ok_or(BookingError::NotFound)
}

/// The Bookings of `date`, or Booking `id`.
async fn read(
    tx: &mut Tx,
    date: Option<Date>,
    id: Option<BookingId>,
) -> Result<Vec<DayBooking>, BookingError> {
    type Row = (
        BookingId,
        Option<String>,
        Option<String>,
        Option<String>,
        Option<String>,
        String,
        String,
    );
    // Staff see who is coming: the details given for this Booking, else
    // (Bookings from before they were kept) the Guest's (D51).
    let rows: Vec<Row> = sqlx::query_as(
        "SELECT b.id, COALESCE(b.contact_name, g.name), COALESCE(b.contact_phone, g.phone),
                COALESCE(b.contact_email, g.email), b.note, b.channel, b.language
         FROM bookings b
         LEFT JOIN guests g ON g.id = b.guest_id
         WHERE ($1::date IS NULL OR b.seating_date = $1::date)
           AND ($2::uuid IS NULL OR b.id = $2)
         ORDER BY b.seating_starts, b.arrival_at, b.created_at",
    )
    .bind(date.map(|d| d.to_string()))
    .bind(id)
    .fetch_all(&mut **tx)
    .await?;
    let mut day = Vec::with_capacity(rows.len());
    for (id, name, phone, email, note, channel, language) in rows {
        day.push(DayBooking {
            booking: load(tx, id, false).await?,
            name,
            phone,
            email,
            note,
            channel,
            language,
        });
    }
    Ok(day)
}
