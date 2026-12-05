//! Seatings: the Weekly Schedule, Schedule Exceptions, and the Seatings a
//! Restaurant offers on a given date.
//!
//! A Restaurant's day runs from 06:00 to 06:00 the next morning: a Seating
//! starts at 06:00 or later and ends by 06:00 the next day, so one day's late
//! Seating never meets the next day's first. A Seating belongs to the day it
//! starts. Times are wall-clock times in the Restaurant's time zone; turning
//! them into instants is where daylight saving is handled.

use jiff::{
    SignedDuration, Timestamp,
    civil::{Date, Time, Weekday},
    tz::TimeZone,
};
use serde::{Deserialize, Serialize};
use serde_json::json;
use sqlx::types::Json;
use tablr_platform::audit;
use tablr_platform::{
    actor::{Actor, Who},
    db::{Db, Tx},
    id,
};

use crate::{SetupError, guard, text::Translated};

id!(
    /// A Schedule Exception.
    ExceptionId
);

const DAY: i32 = 24 * 60;
/// The Restaurant's day starts at 06:00 and ends at 06:00 the next day.
const DAY_STARTS: i32 = 6 * 60;
const DAY_ENDS: i32 = DAY + DAY_STARTS;
/// Last Arrival when none is given: this long before the end.
const DEFAULT_LAST_ARRIVAL_BEFORE_END: i32 = 90;

/// A Seating as set up: wall-clock times, as minutes from midnight of the day
/// it belongs to (an end of 30 h 30 min = 1830 means 06:30 the next day, which
/// is out of range; 00:30 the next day is 1470).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Seating {
    pub name: Translated,
    starts: i32,
    last_arrival: i32,
    ends: i32,
}

impl Seating {
    /// A Seating from wall-clock times. An end at or before the start means
    /// the next day. Without a Last Arrival, it is 90 minutes before the end,
    /// or the start for a shorter Seating.
    pub fn new(
        name: Translated,
        starts: Time,
        last_arrival: Option<Time>,
        ends: Time,
    ) -> Result<Self, SetupError> {
        let starts = minutes(starts);
        let mut ends = minutes(ends);
        if ends <= starts {
            ends += DAY;
        }
        let last_arrival = match last_arrival {
            Some(t) => {
                let mut m = minutes(t);
                if m < starts {
                    m += DAY;
                }
                m
            }
            None => (ends - DEFAULT_LAST_ARRIVAL_BEFORE_END).max(starts),
        };
        Self::from_minutes(name, starts, last_arrival, ends)
    }

    fn from_minutes(
        name: Translated,
        starts: i32,
        last_arrival: i32,
        ends: i32,
    ) -> Result<Self, SetupError> {
        if !(DAY_STARTS..DAY).contains(&starts) {
            return Err(SetupError::Invalid(
                "a Seating starts at 06:00 or later".into(),
            ));
        }
        if ends > DAY_ENDS {
            return Err(SetupError::Invalid(
                "a Seating ends by 06:00 the next day".into(),
            ));
        }
        if !(starts..ends).contains(&last_arrival) {
            return Err(SetupError::Invalid(
                "the Last Arrival is from the start of the Seating and before its end".into(),
            ));
        }
        Ok(Self {
            name,
            starts,
            last_arrival,
            ends,
        })
    }

    pub fn starts(&self) -> Time {
        time(self.starts)
    }
    pub fn last_arrival(&self) -> Time {
        time(self.last_arrival)
    }
    pub fn ends(&self) -> Time {
        time(self.ends)
    }
    /// Whether the Seating ends the next day.
    pub fn ends_next_day(&self) -> bool {
        self.ends > DAY
    }

    /// This Seating on `date`, as instants in `tz`.
    pub fn on(&self, date: Date, tz: &TimeZone) -> SeatingOn {
        let at = |m: i32| {
            let dt = date.to_datetime(Time::midnight()) + SignedDuration::from_mins(i64::from(m));
            // A time skipped by the spring clock change moves forward; a time
            // repeated in autumn takes its first occurrence.
            tz.to_ambiguous_timestamp(dt)
                .compatible()
                .expect("a date within jiff's range")
        };
        SeatingOn {
            name: self.name.clone(),
            date,
            starts: at(self.starts),
            last_arrival: at(self.last_arrival),
            ends: at(self.ends),
        }
    }
}

/// A Seating on a date: when it starts, the Last Arrival and when it ends,
/// as instants. The Hold Period of its Bookings is `starts..ends`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SeatingOn {
    pub name: Translated,
    pub date: Date,
    pub starts: Timestamp,
    pub last_arrival: Timestamp,
    pub ends: Timestamp,
}

/// Checks that the Seatings of one day do not overlap (touching is fine), and
/// sorts them by start.
pub fn day_plan(mut seatings: Vec<Seating>) -> Result<Vec<Seating>, SetupError> {
    seatings.sort_by_key(|s| s.starts);
    if let Some(pair) = seatings.windows(2).find(|w| w[1].starts < w[0].ends) {
        return Err(SetupError::Invalid(format!(
            "Seatings overlap: {}–{} and {}–{}",
            pair[0].starts(),
            pair[0].ends(),
            pair[1].starts(),
            pair[1].ends()
        )));
    }
    Ok(seatings)
}

/// The Seatings of one day, from the Weekly Schedule or the Exception
/// covering it (an Exception with no Seatings means closed).
pub fn resolve(
    date: Date,
    tz: &TimeZone,
    weekly: &[(Weekday, Seating)],
    exception: Option<&[Seating]>,
) -> Vec<SeatingOn> {
    let plan: Vec<&Seating> = match exception {
        Some(seatings) => seatings.iter().collect(),
        None => weekly
            .iter()
            .filter(|(day, _)| *day == date.weekday())
            .map(|(_, s)| s)
            .collect(),
    };
    let mut out: Vec<SeatingOn> = plan.into_iter().map(|s| s.on(date, tz)).collect();
    out.sort_by_key(|s| s.starts);
    out
}

fn minutes(t: Time) -> i32 {
    i32::from(t.hour()) * 60 + i32::from(t.minute())
}

fn time(m: i32) -> Time {
    let m = m.rem_euclid(DAY);
    Time::constant((m / 60) as i8, (m % 60) as i8, 0, 0)
}

// --- Database ---------------------------------------------------------------

/// The Restaurant's Weekly Schedule, by day.
pub async fn weekly_schedule(
    db: &Db,
    actor: &Actor,
) -> Result<Vec<(Weekday, Seating)>, SetupError> {
    let mut tx = db.begin(actor).await?;
    let weekly = load_weekly(&mut tx).await?;
    tx.commit().await?;
    Ok(weekly)
}

/// Replaces the Seatings of one day of the Weekly Schedule. Managers only.
pub async fn set_weekly_seatings(
    db: &Db,
    actor: &Actor,
    day: Weekday,
    seatings: Vec<Seating>,
) -> Result<(), SetupError> {
    crate::require_sensitive(actor)?;
    let seatings = day_plan(seatings)?;
    let mut tx = db.begin(actor).await?;
    let languages = restaurant_languages(&mut tx).await?;
    for s in &seatings {
        s.name.validate("Seating name", &languages)?;
    }
    sqlx::query("DELETE FROM weekly_seatings WHERE weekday = $1")
        .bind(i16::from(day.to_monday_one_offset()))
        .execute(&mut *tx)
        .await?;
    for s in &seatings {
        sqlx::query(
            "INSERT INTO weekly_seatings
                (restaurant_id, weekday, name, starts, last_arrival, ends)
             VALUES ($1, $2, $3, $4, $5, $6)",
        )
        .bind(actor.restaurant)
        .bind(i16::from(day.to_monday_one_offset()))
        .bind(Json(&s.name))
        .bind(s.starts)
        .bind(s.last_arrival)
        .bind(s.ends)
        .execute(&mut *tx)
        .await?;
    }
    // Upcoming Bookings on this weekday must keep their Seating.
    guard::seatings_still_offered(&mut tx, None, Some(i16::from(day.to_monday_one_offset())))
        .await?;
    audit::record(
        &mut tx,
        actor,
        "weekly_schedule.changed",
        json!({ "weekday": day.to_monday_one_offset(), "seatings": seatings.len() }),
    )
    .await?;
    tx.commit().await?;
    Ok(())
}

/// Adds a Schedule Exception from `first` to `last` (inclusive): closed if
/// `seatings` is empty, otherwise those Seatings instead of the Weekly
/// Schedule. Exceptions may not overlap. Staff may do this.
pub async fn add_exception(
    db: &Db,
    actor: &Actor,
    first: Date,
    last: Date,
    seatings: Vec<Seating>,
    note: Option<&str>,
) -> Result<ExceptionId, SetupError> {
    require_staff(actor)?;
    if last < first {
        return Err(SetupError::Invalid(
            "a Schedule Exception ends on or after its first day".into(),
        ));
    }
    let mut tx = db.begin(actor).await?;
    let id = insert_exception(&mut tx, actor, first, last, seatings, note).await?;
    tx.commit().await?;
    Ok(id)
}

/// Adds the Exception within `tx`: checks it, keeps upcoming Bookings'
/// Seatings, and records it in the Audit Log.
async fn insert_exception(
    tx: &mut Tx,
    actor: &Actor,
    first: Date,
    last: Date,
    seatings: Vec<Seating>,
    note: Option<&str>,
) -> Result<ExceptionId, SetupError> {
    let seatings = day_plan(seatings)?;
    let languages = restaurant_languages(tx).await?;
    for s in &seatings {
        s.name.validate("Seating name", &languages)?;
    }
    let id = ExceptionId::new();
    sqlx::query(
        "INSERT INTO schedule_exceptions (id, restaurant_id, first_day, last_day, note)
         VALUES ($1, $2, $3::date, $4::date, $5)",
    )
    .bind(id)
    .bind(actor.restaurant)
    .bind(first.to_string())
    .bind(last.to_string())
    .bind(note.map(str::trim).filter(|n| !n.is_empty()))
    .execute(&mut **tx)
    .await
    .map_err(|e| {
        if e.as_database_error().and_then(|d| d.code()).as_deref() == Some("23P01") {
            SetupError::Invalid(format!(
                "{first} to {last} overlaps another Schedule Exception"
            ))
        } else {
            SetupError::Database(e)
        }
    })?;
    for s in &seatings {
        sqlx::query(
            "INSERT INTO exception_seatings
                (restaurant_id, exception_id, name, starts, last_arrival, ends)
             VALUES ($1, $2, $3, $4, $5, $6)",
        )
        .bind(actor.restaurant)
        .bind(id)
        .bind(Json(&s.name))
        .bind(s.starts)
        .bind(s.last_arrival)
        .bind(s.ends)
        .execute(&mut **tx)
        .await?;
    }
    guard::seatings_still_offered(tx, Some((first, last)), None).await?;
    audit::record(
        tx,
        actor,
        "schedule_exception.added",
        json!({ "exception": id, "first": first, "last": last, "seatings": seatings.len() }),
    )
    .await?;
    Ok(id)
}

/// A Schedule Exception as set up.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Exception {
    pub id: ExceptionId,
    pub first: Date,
    pub last: Date,
    /// Empty when the Restaurant is closed.
    pub seatings: Vec<Seating>,
    pub note: Option<String>,
}

/// The Schedule Exceptions that end on or after `from`, soonest first.
/// Staff may see them.
pub async fn exceptions_from(
    db: &Db,
    actor: &Actor,
    from: Date,
) -> Result<Vec<Exception>, SetupError> {
    require_staff(actor)?;
    let mut tx = db.begin(actor).await?;
    let rows: Vec<(ExceptionId, String, String, Option<String>)> = sqlx::query_as(
        "SELECT id, first_day::text, last_day::text, note FROM schedule_exceptions
         WHERE last_day >= $1::date ORDER BY first_day",
    )
    .bind(from.to_string())
    .fetch_all(&mut *tx)
    .await?;
    let mut found = Vec::with_capacity(rows.len());
    for (id, first, last, note) in rows {
        found.push(Exception {
            id,
            first: parse_date(&first)?,
            last: parse_date(&last)?,
            seatings: exception_seatings(&mut tx, id).await?,
            note,
        });
    }
    tx.commit().await?;
    Ok(found)
}

/// Closes the Seating starting at `starts` on `date`, keeping the day's
/// others: a one-day Schedule Exception, or a change to the one already
/// there. Its Bookings must have been cancelled first. Staff may do this.
pub async fn close_seating(
    db: &Db,
    actor: &Actor,
    date: Date,
    starts: Time,
    note: Option<&str>,
) -> Result<ExceptionId, SetupError> {
    require_staff(actor)?;
    let mut tx = db.begin(actor).await?;
    let existing: Option<(ExceptionId, String, String, Option<String>)> = sqlx::query_as(
        "SELECT id, first_day::text, last_day::text, note FROM schedule_exceptions
         WHERE $1::date BETWEEN first_day AND last_day FOR UPDATE",
    )
    .bind(date.to_string())
    .fetch_optional(&mut *tx)
    .await?;
    let (current, kept_note) = match &existing {
        Some((_, first, last, _)) if first != last => {
            return Err(SetupError::Invalid(format!(
                "{date} is part of the Schedule Exception from {first} to {last}: change that one"
            )));
        }
        Some((id, _, _, note)) => (exception_seatings(&mut tx, *id).await?, note.clone()),
        None => (
            load_weekly(&mut tx)
                .await?
                .into_iter()
                .filter(|(day, _)| *day == date.weekday())
                .map(|(_, s)| s)
                .collect(),
            None,
        ),
    };
    let remaining: Vec<Seating> = current
        .iter()
        .filter(|s| s.starts() != starts)
        .cloned()
        .collect();
    if remaining.len() == current.len() {
        return Err(SetupError::NotFound("Seating"));
    }
    if let Some((id, ..)) = &existing {
        sqlx::query("DELETE FROM schedule_exceptions WHERE id = $1")
            .bind(id)
            .execute(&mut *tx)
            .await?;
    }
    let note = note.map(str::to_owned).or(kept_note);
    let id = insert_exception(&mut tx, actor, date, date, remaining, note.as_deref()).await?;
    tx.commit().await?;
    Ok(id)
}

async fn exception_seatings(tx: &mut Tx, id: ExceptionId) -> Result<Vec<Seating>, SetupError> {
    let rows = sqlx::query_as::<_, (Json<Translated>, i32, i32, i32)>(
        "SELECT name, starts, last_arrival, ends FROM exception_seatings
         WHERE exception_id = $1 ORDER BY starts",
    )
    .bind(id)
    .fetch_all(&mut **tx)
    .await?;
    rows.into_iter()
        .map(|(Json(name), s, l, e)| Seating::from_minutes(name, s, l, e))
        .collect()
}

fn parse_date(d: &str) -> Result<Date, SetupError> {
    d.parse()
        .map_err(|_| SetupError::Invalid("an unreadable date".into()))
}

/// Removes a Schedule Exception; the Weekly Schedule applies again.
pub async fn remove_exception(db: &Db, actor: &Actor, id: ExceptionId) -> Result<(), SetupError> {
    require_staff(actor)?;
    let mut tx = db.begin(actor).await?;
    let range: Option<(String, String)> = sqlx::query_as(
        "DELETE FROM schedule_exceptions WHERE id = $1
         RETURNING first_day::text, last_day::text",
    )
    .bind(id)
    .fetch_optional(&mut *tx)
    .await?;
    let (first, last) = range.ok_or(SetupError::NotFound("Schedule Exception"))?;
    let parse = |d: String| {
        d.parse::<Date>()
            .map_err(|_| SetupError::Invalid("an unreadable date".into()))
    };
    // The Weekly Schedule applies again: Bookings made for the Exception's
    // Seatings must find them there.
    guard::seatings_still_offered(&mut tx, Some((parse(first)?, parse(last)?)), None).await?;
    audit::record(
        &mut tx,
        actor,
        "schedule_exception.removed",
        json!({ "exception": id }),
    )
    .await?;
    tx.commit().await?;
    Ok(())
}

/// The Seatings the Restaurant offers on `date`.
pub async fn seatings_on(db: &Db, actor: &Actor, date: Date) -> Result<Vec<SeatingOn>, SetupError> {
    let mut tx = db.begin(actor).await?;
    let seatings = load_seatings_on(&mut tx, date).await?;
    tx.commit().await?;
    Ok(seatings)
}

/// The Seatings on `date`, within a transaction already isolated to the
/// Restaurant.
pub async fn load_seatings_on(tx: &mut Tx, date: Date) -> Result<Vec<SeatingOn>, SetupError> {
    let time_zone: String = sqlx::query_scalar("SELECT time_zone FROM restaurants")
        .fetch_optional(&mut **tx)
        .await?
        .ok_or(SetupError::NotFound("Restaurant"))?;
    let tz = TimeZone::get(&time_zone)
        .map_err(|_| SetupError::Invalid(format!("unknown time zone {time_zone:?}")))?;

    let exception: Option<ExceptionId> = sqlx::query_scalar(
        "SELECT id FROM schedule_exceptions WHERE $1::date BETWEEN first_day AND last_day",
    )
    .bind(date.to_string())
    .fetch_optional(&mut **tx)
    .await?;
    let seatings = match exception {
        Some(id) => {
            let rows = sqlx::query_as::<_, (Json<Translated>, i32, i32, i32)>(
                "SELECT name, starts, last_arrival, ends FROM exception_seatings
                 WHERE exception_id = $1",
            )
            .bind(id)
            .fetch_all(&mut **tx)
            .await?;
            let plan = rows
                .into_iter()
                .map(|(Json(name), s, l, e)| Seating::from_minutes(name, s, l, e))
                .collect::<Result<Vec<_>, _>>()?;
            resolve(date, &tz, &[], Some(&plan))
        }
        None => resolve(date, &tz, &load_weekly(tx).await?, None),
    };
    Ok(seatings)
}

fn require_staff(actor: &Actor) -> Result<(), SetupError> {
    match actor.who {
        Who::Member { .. } | Who::PairedDevice(_) | Who::Agency { .. } => Ok(()),
        Who::Public => Err(SetupError::Forbidden),
    }
}

async fn restaurant_languages(tx: &mut Tx) -> Result<Vec<String>, SetupError> {
    sqlx::query_scalar("SELECT languages FROM restaurants")
        .fetch_optional(&mut **tx)
        .await?
        .ok_or(SetupError::NotFound("Restaurant"))
}

async fn load_weekly(tx: &mut Tx) -> Result<Vec<(Weekday, Seating)>, SetupError> {
    let rows = sqlx::query_as::<_, (i16, Json<Translated>, i32, i32, i32)>(
        "SELECT weekday, name, starts, last_arrival, ends FROM weekly_seatings
         ORDER BY weekday, starts",
    )
    .fetch_all(&mut **tx)
    .await?;
    rows.into_iter()
        .map(|(day, Json(name), s, l, e)| {
            let day = Weekday::from_monday_one_offset(day as i8)
                .map_err(|_| SetupError::Invalid(format!("weekday {day}")))?;
            Ok((day, Seating::from_minutes(name, s, l, e)?))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use jiff::civil::{date, time};

    use super::*;

    fn dinner(starts: Time, last: Option<Time>, ends: Time) -> Seating {
        Seating::new(Translated::of([("fr", "Dîner")]), starts, last, ends).unwrap()
    }

    fn brussels() -> TimeZone {
        TimeZone::get("Europe/Brussels").unwrap()
    }

    fn utc(s: &str) -> Timestamp {
        s.parse().unwrap()
    }

    #[test]
    fn last_arrival_defaults_to_90_minutes_before_the_end() {
        let s = dinner(time(19, 0, 0, 0), None, time(23, 0, 0, 0));
        assert_eq!(s.last_arrival(), time(21, 30, 0, 0));
        let short = dinner(time(12, 0, 0, 0), None, time(13, 0, 0, 0));
        assert_eq!(short.last_arrival(), time(12, 0, 0, 0));
    }

    #[test]
    fn a_seating_may_end_after_midnight_but_by_six() {
        let late = dinner(
            time(19, 0, 0, 0),
            Some(time(23, 30, 0, 0)),
            time(1, 0, 0, 0),
        );
        assert!(late.ends_next_day());
        let name = Translated::of([("fr", "Nuit")]);
        assert!(Seating::new(name.clone(), time(22, 0, 0, 0), None, time(6, 30, 0, 0)).is_err());
        assert!(Seating::new(name, time(5, 0, 0, 0), None, time(9, 0, 0, 0)).is_err());
    }

    #[test]
    fn the_last_arrival_falls_within_the_seating() {
        let name = Translated::of([("fr", "Dîner")]);
        let at = |h| time(h, 0, 0, 0);
        assert!(Seating::new(name.clone(), at(19), Some(at(23)), at(23)).is_err());
        // 18:00 is before a 19:00 start, so it would mean 18:00 the next day.
        assert!(Seating::new(name.clone(), at(19), Some(at(18)), at(23)).is_err());
        assert!(Seating::new(name, at(19), Some(at(22)), at(23)).is_ok());
    }

    #[test]
    fn seatings_of_a_day_may_touch_but_not_overlap() {
        let lunch = dinner(time(12, 0, 0, 0), None, time(14, 0, 0, 0));
        let afternoon = dinner(time(14, 0, 0, 0), None, time(16, 0, 0, 0));
        let overlapping = dinner(time(13, 30, 0, 0), None, time(15, 0, 0, 0));
        assert!(day_plan(vec![afternoon.clone(), lunch.clone()]).is_ok());
        assert!(day_plan(vec![lunch, overlapping]).is_err());
    }

    #[test]
    fn brussels_is_utc_plus_one_in_winter_and_plus_two_in_summer() {
        let s = dinner(time(19, 0, 0, 0), None, time(23, 0, 0, 0));
        assert_eq!(
            s.on(date(2027, 1, 15), &brussels()).starts,
            utc("2027-01-15T18:00:00Z")
        );
        assert_eq!(
            s.on(date(2027, 7, 15), &brussels()).starts,
            utc("2027-07-15T17:00:00Z")
        );
    }

    #[test]
    fn the_spring_clock_change_shortens_a_late_seating() {
        // Saturday 27 March 2027, 22:00 → 04:00; at 02:00 the clocks jump to 03:00.
        let late = dinner(
            time(22, 0, 0, 0),
            Some(time(23, 30, 0, 0)),
            time(4, 0, 0, 0),
        );
        let on = late.on(date(2027, 3, 27), &brussels());
        assert_eq!(on.starts, utc("2027-03-27T21:00:00Z"));
        assert_eq!(on.ends, utc("2027-03-28T02:00:00Z"));
        assert_eq!(
            on.ends.duration_since(on.starts),
            SignedDuration::from_hours(5)
        );
    }

    #[test]
    fn the_autumn_clock_change_lengthens_a_late_seating() {
        // Saturday 30 October 2027, 22:00 → 04:00; at 03:00 the clocks go back to 02:00.
        let late = dinner(
            time(22, 0, 0, 0),
            Some(time(23, 30, 0, 0)),
            time(4, 0, 0, 0),
        );
        let on = late.on(date(2027, 10, 30), &brussels());
        assert_eq!(on.starts, utc("2027-10-30T20:00:00Z"));
        assert_eq!(on.ends, utc("2027-10-31T03:00:00Z"));
        assert_eq!(
            on.ends.duration_since(on.starts),
            SignedDuration::from_hours(7)
        );
    }

    #[test]
    fn a_time_skipped_in_spring_moves_forward() {
        // 02:30 does not exist on 28 March 2027 in Brussels: it becomes 03:30 CEST.
        let late = dinner(
            time(22, 0, 0, 0),
            Some(time(23, 0, 0, 0)),
            time(2, 30, 0, 0),
        );
        let on = late.on(date(2027, 3, 27), &brussels());
        assert_eq!(on.ends, utc("2027-03-28T01:30:00Z"));
    }

    #[test]
    fn an_exception_replaces_the_weekly_schedule_and_empty_means_closed() {
        let monday = date(2027, 3, 1);
        assert_eq!(monday.weekday(), Weekday::Monday);
        let weekly = vec![(
            Weekday::Monday,
            dinner(time(19, 0, 0, 0), None, time(23, 0, 0, 0)),
        )];
        assert_eq!(resolve(monday, &brussels(), &weekly, None).len(), 1);
        assert_eq!(
            resolve(date(2027, 3, 2), &brussels(), &weekly, None).len(),
            0
        );
        assert!(resolve(monday, &brussels(), &weekly, Some(&[])).is_empty());
        let brunch = dinner(time(10, 0, 0, 0), None, time(14, 0, 0, 0));
        let special = resolve(monday, &brussels(), &weekly, Some(&[brunch]));
        assert_eq!(special.len(), 1);
        assert_eq!(special[0].starts, utc("2027-03-01T09:00:00Z"));
    }
}
