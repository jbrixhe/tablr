//! A day's Bookings as Staff see them: each with who booked and how, for the
//! Staff app's day view.

use jiff::civil::Date;
use tablr_guests::GuestId;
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
    /// The Guest it belongs to, with Staff's note and how their past
    /// Bookings went; none for a walk-in without details.
    pub guest: Option<GuestBrief>,
}

/// What Staff want to know about a Guest at a glance.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GuestBrief {
    pub id: GuestId,
    /// The Guest's name in their record, which may differ from the one given.
    pub name: String,
    pub note: Option<String>,
    pub visits: i64,
    pub no_shows: i64,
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
    #[derive(sqlx::FromRow)]
    struct Row {
        id: BookingId,
        name: Option<String>,
        phone: Option<String>,
        email: Option<String>,
        note: Option<String>,
        channel: String,
        language: String,
        guest_id: Option<GuestId>,
        guest_name: Option<String>,
        guest_note: Option<String>,
        visits: i64,
        no_shows: i64,
    }
    // Staff see who is coming: the details given for this Booking, else
    // (Bookings from before they were kept) the Guest's (D51).
    let rows: Vec<Row> = sqlx::query_as(
        "SELECT b.id, COALESCE(b.contact_name, g.name) AS name,
                COALESCE(b.contact_phone, g.phone) AS phone,
                COALESCE(b.contact_email, g.email) AS email, b.note, b.channel, b.language,
                g.id AS guest_id, g.name AS guest_name, g.note AS guest_note,
                COALESCE(past.visits, 0) AS visits, COALESCE(past.no_shows, 0) AS no_shows
         FROM bookings b
         LEFT JOIN guests g ON g.id = b.guest_id
         LEFT JOIN LATERAL (
             SELECT count(*) FILTER (WHERE p.outcome = 'arrived') AS visits,
                    count(*) FILTER (WHERE p.outcome = 'no_show') AS no_shows
             FROM bookings p WHERE p.guest_id = b.guest_id AND p.id <> b.id
         ) past ON true
         WHERE ($1::date IS NULL OR b.seating_date = $1::date)
           AND ($2::uuid IS NULL OR b.id = $2)
         ORDER BY b.seating_starts, b.arrival_at, b.created_at",
    )
    .bind(date.map(|d| d.to_string()))
    .bind(id)
    .fetch_all(&mut **tx)
    .await?;
    let mut day = Vec::with_capacity(rows.len());
    for r in rows {
        day.push(DayBooking {
            booking: load(tx, r.id, false).await?,
            name: r.name,
            phone: r.phone,
            email: r.email,
            note: r.note,
            channel: r.channel,
            language: r.language,
            guest: match (r.guest_id, r.guest_name) {
                (Some(id), Some(name)) => Some(GuestBrief {
                    id,
                    name,
                    note: r.guest_note,
                    visits: r.visits,
                    no_shows: r.no_shows,
                }),
                _ => None,
            },
        });
    }
    Ok(day)
}
