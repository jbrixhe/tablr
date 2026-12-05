//! Guest records for Staff: finding a Guest, their visit history and
//! No-shows, and Staff's notes about them. Staff only.

use jiff::{Timestamp, civil::Date};
use serde_json::json;
use tablr_guests::GuestId;
use tablr_platform::{actor::Actor, audit, db::Db};

use crate::{BookingError, BookingId, Outcome, Status, lifecycle::require_staff};

/// A Guest with how their Bookings went.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GuestSummary {
    pub id: GuestId,
    pub name: String,
    pub email: Option<String>,
    pub phone: Option<String>,
    pub note: Option<String>,
    /// Bookings marked Arrived.
    pub visits: i64,
    pub no_shows: i64,
    /// Bookings the Guest cancelled themselves.
    pub cancellations: i64,
    /// The day of their last visit.
    pub last_visit: Option<Date>,
}

/// One of a Guest's Bookings, newest first.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HistoryLine {
    pub id: BookingId,
    pub date: Date,
    pub arrival_at: Timestamp,
    pub party_size: i32,
    pub status: Status,
    pub outcome: Option<Outcome>,
    pub channel: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GuestRecord {
    pub guest: GuestSummary,
    pub language: Option<String>,
    pub history: Vec<HistoryLine>,
}

/// What Staff change about a Guest.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct GuestUpdate {
    pub name: String,
    pub email: Option<String>,
    pub phone: Option<String>,
    pub note: Option<String>,
}

#[derive(sqlx::FromRow)]
struct SummaryRow {
    id: GuestId,
    name: String,
    email: Option<String>,
    phone: Option<String>,
    note: Option<String>,
    visits: i64,
    no_shows: i64,
    cancellations: i64,
    last_visit: Option<String>,
}

impl SummaryRow {
    fn summary(self) -> GuestSummary {
        GuestSummary {
            id: self.id,
            name: self.name,
            email: self.email,
            phone: self.phone,
            note: self.note,
            visits: self.visits,
            no_shows: self.no_shows,
            cancellations: self.cancellations,
            last_visit: self.last_visit.and_then(|d| d.parse().ok()),
        }
    }
}

const SUMMARY: &str = "SELECT g.id, g.name, g.email, g.phone, g.note,
        count(b.id) FILTER (WHERE b.outcome = 'arrived') AS visits,
        count(b.id) FILTER (WHERE b.outcome = 'no_show') AS no_shows,
        count(b.id) FILTER (WHERE b.cancelled_by = 'guest') AS cancellations,
        max(b.seating_date) FILTER (WHERE b.outcome = 'arrived')::text AS last_visit
    FROM guests g LEFT JOIN bookings b ON b.guest_id = g.id";

/// The Guests whose name, email address or phone number contains `query`,
/// most recently booked first; with an empty query, the most recent ones.
/// At most 50.
pub async fn search_guests(
    db: &Db,
    actor: &Actor,
    query: &str,
) -> Result<Vec<GuestSummary>, BookingError> {
    require_staff(actor)?;
    let query = query.trim();
    let like = format!(
        "%{}%",
        query
            .replace('\\', "\\\\")
            .replace('%', "\\%")
            .replace('_', "\\_")
    );
    let digits: String = query.chars().filter(char::is_ascii_digit).collect();
    // "0476 11 22 33" is stored as +32476112233: match on the digits after
    // the leading 0 too.
    let digits = digits.trim_start_matches('0').to_owned();
    let mut tx = db.begin(actor).await?;
    let rows: Vec<SummaryRow> = sqlx::query_as(&format!(
        "{SUMMARY}
         WHERE g.anonymised_at IS NULL
           AND ($1 = '%%'
            OR g.name ILIKE $1 OR g.email ILIKE $1
            OR (length($2) >= 3 AND g.phone LIKE '%' || $2 || '%'))
         GROUP BY g.id
         ORDER BY max(b.seating_starts) DESC NULLS LAST, g.name
         LIMIT 50"
    ))
    .bind(&like)
    .bind(&digits)
    .fetch_all(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(rows.into_iter().map(SummaryRow::summary).collect())
}

/// A Guest with every Booking they made. Staff only.
pub async fn guest_record(
    db: &Db,
    actor: &Actor,
    id: GuestId,
) -> Result<GuestRecord, BookingError> {
    require_staff(actor)?;
    let mut tx = db.begin(actor).await?;
    let summary: SummaryRow = sqlx::query_as(&format!("{SUMMARY} WHERE g.id = $1 GROUP BY g.id"))
        .bind(id)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or(BookingError::NotFound)?;
    let language: Option<String> = sqlx::query_scalar("SELECT language FROM guests WHERE id = $1")
        .bind(id)
        .fetch_one(&mut *tx)
        .await?;
    type Row = (
        BookingId,
        String,
        String,
        i32,
        String,
        Option<String>,
        String,
    );
    let rows: Vec<Row> = sqlx::query_as(
        "SELECT id, seating_date::text, arrival_at::text, party_size, status, outcome, channel
         FROM bookings WHERE guest_id = $1
         ORDER BY arrival_at DESC LIMIT 200",
    )
    .bind(id)
    .fetch_all(&mut *tx)
    .await?;
    tx.commit().await?;
    let unreadable = || BookingError::Invalid("an unreadable Booking".into());
    let history = rows
        .into_iter()
        .map(
            |(id, date, arrival, party_size, status, outcome, channel)| {
                Ok(HistoryLine {
                    id,
                    date: date.parse().map_err(|_| unreadable())?,
                    arrival_at: arrival.parse().map_err(|_| unreadable())?,
                    party_size,
                    status: Status::parse(&status).ok_or_else(unreadable)?,
                    outcome: match outcome.as_deref() {
                        None => None,
                        Some("arrived") => Some(Outcome::Arrived),
                        Some("no_show") => Some(Outcome::NoShow),
                        Some(_) => return Err(unreadable()),
                    },
                    channel,
                })
            },
        )
        .collect::<Result<_, BookingError>>()?;
    Ok(GuestRecord {
        guest: summary.summary(),
        language,
        history,
    })
}

/// Corrects a Guest's details or Staff's note about them. Recorded in the
/// Audit Log (which fields, not their values). Staff only.
pub async fn update_guest(
    db: &Db,
    actor: &Actor,
    id: GuestId,
    update: GuestUpdate,
) -> Result<GuestRecord, BookingError> {
    require_staff(actor)?;
    let name = update.name.trim().to_owned();
    if name.is_empty() || name.chars().count() > 200 {
        return Err(BookingError::Invalid(
            "a name of 1 to 200 characters is required".into(),
        ));
    }
    let blank = |s: Option<String>| s.map(|s| s.trim().to_owned()).filter(|s| !s.is_empty());
    let email = blank(update.email)
        .map(|e| tablr_guests::email(&e))
        .transpose()?;
    let note = blank(update.note);
    if note.as_ref().is_some_and(|n| n.chars().count() > 1000) {
        return Err(BookingError::Invalid(
            "the note is longer than 1000 characters".into(),
        ));
    }
    let mut tx = db.begin(actor).await?;
    let phone = match blank(update.phone) {
        Some(p) => {
            let country = crate::restaurant_country(&mut tx).await?;
            Some(tablr_guests::phone(&p, &country)?)
        }
        None => None,
    };
    type Before = (String, Option<String>, Option<String>, Option<String>);
    let before: Before =
        // An anonymised Guest stays anonymous (M8).
        sqlx::query_as(
            "SELECT name, email, phone, note FROM guests
             WHERE id = $1 AND anonymised_at IS NULL FOR UPDATE",
        )
            .bind(id)
            .fetch_optional(&mut *tx)
            .await?
            .ok_or(BookingError::NotFound)?;
    let taken =
        |what: &str| BookingError::Invalid(format!("another Guest already has this {what}"));
    for (column, value, what) in [
        ("email", &email, "email address"),
        ("phone", &phone, "phone number"),
    ] {
        if let Some(v) = value {
            let other: Option<GuestId> = sqlx::query_scalar(&format!(
                "SELECT id FROM guests WHERE {column} = $1 AND id <> $2"
            ))
            .bind(v)
            .bind(id)
            .fetch_optional(&mut *tx)
            .await?;
            if other.is_some() {
                return Err(taken(what));
            }
        }
    }
    sqlx::query("UPDATE guests SET name = $2, email = $3, phone = $4, note = $5 WHERE id = $1")
        .bind(id)
        .bind(&name)
        .bind(&email)
        .bind(&phone)
        .bind(&note)
        .execute(&mut *tx)
        .await?;
    let changed: Vec<&str> = [
        ("name", before.0 != name),
        ("email", before.1 != email),
        ("phone", before.2 != phone),
        ("note", before.3 != note),
    ]
    .into_iter()
    .filter_map(|(f, c)| c.then_some(f))
    .collect();
    audit::record(
        &mut tx,
        actor,
        "guest.changed",
        json!({ "guest": id, "fields": changed }),
    )
    .await?;
    tx.commit().await?;
    guest_record(db, actor, id).await
}
