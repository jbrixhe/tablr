//! Setup changes may not pull the ground from under upcoming Bookings.
//!
//! A change is made inside its transaction, then checked against the
//! Bookings still to come (the `upcoming_bookings` view): each must still find
//! its Seating (same start and end) and its Tables (not removed, and a single
//! Table or a Combination still seating the party). If any does not, the
//! change is refused with the list, and the transaction is rolled back.

use jiff::{Timestamp, civil::Date};
use serde::Serialize;
use tablr_platform::db::Tx;

use crate::{SetupError, schedule::load_seatings_on};

/// An upcoming Booking a setup change would affect.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct AffectedBooking {
    pub id: uuid::Uuid,
    pub seating_date: Date,
    pub seating_starts: Timestamp,
    pub party_size: i32,
}

type Row = (uuid::Uuid, String, i64, i64, i32);

const COLUMNS: &str = "id, seating_date::text,
    (extract(epoch FROM seating_starts) * 1000000)::int8,
    (extract(epoch FROM seating_ends) * 1000000)::int8,
    party_size";

fn affected(rows: Vec<Row>) -> Result<Vec<AffectedBooking>, SetupError> {
    rows.into_iter()
        .map(|(id, date, starts, _, party_size)| {
            Ok(AffectedBooking {
                id,
                seating_date: date
                    .parse()
                    .map_err(|_| SetupError::Invalid("an unreadable Booking date".into()))?,
                seating_starts: micros(starts)?,
                party_size,
            })
        })
        .collect()
}

fn micros(us: i64) -> Result<Timestamp, SetupError> {
    Timestamp::from_microsecond(us)
        .map_err(|_| SetupError::Invalid("a time outside jiff's range".into()))
}

fn refuse(found: Vec<AffectedBooking>) -> Result<(), SetupError> {
    if found.is_empty() {
        Ok(())
    } else {
        Err(SetupError::AffectsBookings(found))
    }
}

/// Every upcoming Booking from `from` to `to` (inclusive, or all if `None`),
/// on the ISO weekday `isodow` if given, still finds its Seating in the
/// schedule as changed in `tx`.
pub(crate) async fn seatings_still_offered(
    tx: &mut Tx,
    dates: Option<(Date, Date)>,
    isodow: Option<i16>,
) -> Result<(), SetupError> {
    let (from, to) = dates.map_or((None, None), |(a, b)| (Some(a), Some(b)));
    let rows: Vec<Row> = sqlx::query_as(&format!(
        "SELECT {COLUMNS} FROM upcoming_bookings
         WHERE ($1::date IS NULL OR seating_date >= $1::date)
           AND ($2::date IS NULL OR seating_date <= $2::date)
           AND ($3::int2 IS NULL OR extract(isodow FROM seating_date) = $3)
         ORDER BY seating_starts"
    ))
    .bind(from.map(|d| d.to_string()))
    .bind(to.map(|d| d.to_string()))
    .bind(isodow)
    .fetch_all(&mut **tx)
    .await?;

    let mut lost = Vec::new();
    let mut offered: Option<(String, Vec<(Timestamp, Timestamp)>)> = None;
    for row in rows {
        let (_, date, starts, ends, _) = &row;
        if offered.as_ref().is_none_or(|(d, _)| d != date) {
            let day: Date = date
                .parse()
                .map_err(|_| SetupError::Invalid("an unreadable Booking date".into()))?;
            let seatings = load_seatings_on(tx, day)
                .await?
                .into_iter()
                .map(|s| (s.starts, s.ends))
                .collect();
            offered = Some((date.clone(), seatings));
        }
        let booked = (micros(*starts)?, micros(*ends)?);
        let kept = offered.as_ref().is_some_and(|(_, s)| s.contains(&booked));
        if !kept {
            lost.push(row);
        }
    }
    refuse(affected(lost)?)
}

/// Every upcoming Booking's Tables are still there and still seat it, in the
/// layout as changed in `tx`.
pub(crate) async fn tables_still_fit(tx: &mut Tx) -> Result<(), SetupError> {
    let rows: Vec<Row> = sqlx::query_as(&format!(
        "SELECT {COLUMNS} FROM upcoming_bookings b
         WHERE EXISTS (SELECT 1 FROM tables t
                       WHERE t.id = ANY (b.tables) AND t.removed_at IS NOT NULL)
            OR EXISTS (SELECT 1 FROM table_combinations c
                       WHERE c.id = b.combination_id
                         AND (c.removed_at IS NOT NULL
                              OR b.party_size NOT BETWEEN c.min_party_size AND c.max_party_size))
            OR (b.combination_id IS NULL AND cardinality(b.tables) = 1
                AND EXISTS (SELECT 1 FROM tables t
                            WHERE t.id = b.tables[1]
                              AND b.party_size NOT BETWEEN t.min_party_size AND t.max_party_size))
         ORDER BY b.seating_starts"
    ))
    .fetch_all(&mut **tx)
    .await?;
    refuse(affected(rows)?)
}
