//! The availability engine: which Seatings and arrival times can take a Party
//! Size, and which Table or Table Combination a Booking would get.
//!
//! Pure: no database, no clock, no I/O. Callers pass in the layout, the
//! booking rules, the Seatings of a date, the current Hold Periods and the
//! time "now", so every rule is testable without Postgres.
//!
//! - A Booking holds its Tables for the whole Seating (ADR 0001), so a Table is
//!   free for a Seating when no Hold Period overlaps it.
//! - Assignment takes the smallest fit: the free Table or Combination, in the
//!   Requested Area if any, whose largest Party Size is smallest. Between equal
//!   fits: fewer Tables first, then Areas in the order the Manager set, then
//!   names with numbers compared as numbers (T2 before T10).
//! - A party larger than every Table and Combination can still be requested:
//!   it becomes a Pending Booking without Tables (Q71).
//! - Guests are held to the Booking Window, Minimum Notice and the largest
//!   online party (Q77); Staff are not.

use jiff::{SignedDuration, Timestamp, ZonedDateTime};
use serde::Serialize;
use tablr_restaurants::{
    layout::{AreaId, CombinationId, Layout, TableId},
    rules::BookingRules,
    schedule::SeatingOn,
};

/// Who is asking: Guests are held to the online limits, Staff are not.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Channel {
    Guest,
    Staff,
}

/// What is being asked for.
#[derive(Debug, Clone)]
pub struct Request {
    pub party_size: i32,
    /// The Requested Area, if any: Tables are only given in it.
    pub area: Option<AreaId>,
    pub channel: Channel,
    /// The current time, in the Restaurant's time zone.
    pub now: ZonedDateTime,
}

/// A Table held by an active Booking from `starts` until `ends`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Hold {
    pub table: TableId,
    pub starts: Timestamp,
    pub ends: Timestamp,
}

/// The Tables a Booking would get.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Assignment {
    /// Set when the Tables are a Table Combination.
    pub combination: Option<CombinationId>,
    /// One Table, or the Tables of the Combination.
    pub tables: Vec<TableId>,
}

/// What a Seating can offer for the request.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub enum Offer {
    /// These Tables are free. The Booking is Confirmed, or Pending with its
    /// Tables held if the party reaches the Approval Threshold.
    Tables {
        assignment: Assignment,
        needs_approval: bool,
    },
    /// The party is larger than every Table and Combination: it can be
    /// requested as a Pending Booking without Tables, which Staff place (Q71).
    OnRequest,
    /// No fitting Table or Combination is free.
    Full,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SeatingAvailability {
    pub seating: SeatingOn,
    /// The arrival times that may be chosen, from the start to the Last
    /// Arrival, every arrival interval; for Guests, only those within the
    /// Booking Window and after the Minimum Notice.
    pub arrival_times: Vec<Timestamp>,
    pub offer: Offer,
}

/// Why nothing can be offered at all.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum Refusal {
    #[error("a Party Size is at least 1")]
    NoParty,
    #[error("parties over {0} are asked to call the Restaurant")]
    CallTheRestaurant(i32),
    #[error("the Requested Area does not exist")]
    UnknownArea,
}

/// The Seatings of a date (from `schedule::seatings_on`) that the request can
/// choose from, each with its arrival times and what it offers. A Seating
/// with no arrival time left for this request is left out.
pub fn availability(
    layout: &Layout,
    rules: &BookingRules,
    seatings: &[SeatingOn],
    holds: &[Hold],
    request: &Request,
) -> Result<Vec<SeatingAvailability>, Refusal> {
    let party = request.party_size;
    if party < 1 {
        return Err(Refusal::NoParty);
    }
    if request.channel == Channel::Guest && party > rules.largest_online_party {
        return Err(Refusal::CallTheRestaurant(rules.largest_online_party));
    }
    if let Some(area) = request.area
        && !layout.areas.iter().any(|a| a.id == area)
    {
        return Err(Refusal::UnknownArea);
    }
    let oversized = party > largest_party(layout);

    Ok(seatings
        .iter()
        .filter_map(|seating| {
            let arrival_times = arrival_times(seating, rules, request);
            if arrival_times.is_empty() {
                return None;
            }
            let offer = if oversized {
                Offer::OnRequest
            } else {
                match assign(layout, seating, holds, party, request.area) {
                    Some(assignment) => Offer::Tables {
                        assignment,
                        needs_approval: rules.needs_approval(party),
                    },
                    None => Offer::Full,
                }
            };
            Some(SeatingAvailability {
                seating: seating.clone(),
                arrival_times,
                offer,
            })
        })
        .collect())
}

/// The largest Party Size any Table or Combination seats.
pub fn largest_party(layout: &Layout) -> i32 {
    let tables = layout.tables.iter().map(|t| t.party_sizes.max);
    let combinations = layout.combinations.iter().map(|c| c.party_sizes.max);
    tables.chain(combinations).max().unwrap_or(0)
}

/// The smallest free Table or Combination that seats `party` in the Seating,
/// in `area` if given.
pub fn assign(
    layout: &Layout,
    seating: &SeatingOn,
    holds: &[Hold],
    party: i32,
    area: Option<AreaId>,
) -> Option<Assignment> {
    let free = |table: &TableId| {
        !holds
            .iter()
            .any(|h| h.table == *table && h.starts < seating.ends && seating.starts < h.ends)
    };
    let in_area = |a: AreaId| area.is_none_or(|wanted| wanted == a);

    // Smallest fit first; between equal fits, fewer Tables, then the Areas in
    // their set order, then names in natural order, so the choice is the same
    // every time and fills the first Area before the next.
    let area_rank = |a: AreaId| {
        layout
            .areas
            .iter()
            .position(|x| x.id == a)
            .unwrap_or(usize::MAX)
    };
    let tables = layout
        .tables
        .iter()
        .filter(|t| in_area(t.area) && t.party_sizes.seats(party) && free(&t.id))
        .map(|t| {
            (
                (t.party_sizes.max, 1, area_rank(t.area), natural(&t.name)),
                Assignment {
                    combination: None,
                    tables: vec![t.id],
                },
            )
        });
    let combinations = layout
        .combinations
        .iter()
        .filter(|c| in_area(c.area) && c.party_sizes.seats(party) && c.tables.iter().all(free))
        .map(|c| {
            (
                (
                    c.party_sizes.max,
                    c.tables.len(),
                    area_rank(c.area),
                    natural(&c.name),
                ),
                Assignment {
                    combination: Some(c.id),
                    tables: c.tables.clone(),
                },
            )
        });
    tables
        .chain(combinations)
        .min_by(|a, b| a.0.cmp(&b.0))
        .map(|(_, assignment)| assignment)
}

/// A part of a name: a run of digits, compared as a number, or other text.
#[derive(Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Part<'a> {
    /// Digits without leading zeros: shorter is smaller, then digit by digit.
    Number(usize, &'a str),
    Text(&'a str),
}

/// A name's sort key in natural order: "T2" < "T10" < "T11+T12".
fn natural(name: &str) -> Vec<Part<'_>> {
    let mut parts = Vec::new();
    let mut rest = name;
    while let Some(first) = rest.chars().next() {
        let digits = first.is_ascii_digit();
        let len = rest
            .find(|c: char| c.is_ascii_digit() != digits)
            .unwrap_or(rest.len());
        let (run, tail) = rest.split_at(len);
        parts.push(if digits {
            let n = run.trim_start_matches('0');
            Part::Number(n.len(), n)
        } else {
            Part::Text(run)
        });
        rest = tail;
    }
    parts
}

/// From the start to the Last Arrival, every arrival interval; for Guests,
/// only within the Booking Window and after the Minimum Notice. Steps are in
/// real time, so they stay evenly spaced across a clock change.
fn arrival_times(seating: &SeatingOn, rules: &BookingRules, request: &Request) -> Vec<Timestamp> {
    let step = SignedDuration::from_mins(i64::from(rules.arrival_interval_minutes.max(1)));
    let mut times = Vec::new();
    let mut at = seating.starts;
    while at <= seating.last_arrival {
        times.push(at);
        at = at
            .checked_add(step)
            .expect("arrival times stay within jiff's range");
    }
    if request.channel == Channel::Staff {
        return times;
    }
    let last_day = request
        .now
        .date()
        .checked_add(jiff::Span::new().days(i64::from(rules.booking_window_days)))
        .expect("the Booking Window stays within jiff's range");
    if seating.date > last_day {
        return vec![];
    }
    let earliest = request
        .now
        .timestamp()
        .checked_add(rules.minimum_notice())
        .expect("the Minimum Notice stays within jiff's range");
    times.retain(|t| *t >= earliest);
    times
}

#[cfg(test)]
mod tests {
    use super::natural;

    #[test]
    fn names_sort_with_numbers_as_numbers() {
        let mut names = ["T10", "T2", "T11+T12", "T3+T4", "T1", "Bar"];
        names.sort_by_key(|n| natural(n));
        assert_eq!(names, ["Bar", "T1", "T2", "T3+T4", "T10", "T11+T12"]);
    }
}
