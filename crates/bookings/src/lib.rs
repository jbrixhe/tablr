//! Bookings: creating them, holding their Tables, and later their lifecycle.
//!
//! A Booking holds each of its Tables for the whole Seating (ADR 0001). The
//! database refuses two active holds on one Table at the same time, and
//! Bookings for one Restaurant and day are made one at a time, so the last
//! free Table goes to exactly one of several simultaneous requests.

use jiff::{
    SignedDuration, Timestamp,
    civil::{Date, Time},
    tz::TimeZone,
};
use serde::Serialize;
use tablr_availability::{
    Assignment, Channel, Hold, Offer, Refusal, Request, SeatingAvailability, availability,
};
use tablr_guests::{Details, GuestError, GuestId, find_or_create};
use tablr_platform::{
    actor::{Actor, Who},
    db::{Db, Tx},
    id,
};
use tablr_restaurants::{
    SetupError,
    layout::{AreaId, CombinationId, TableId, load_layout, load_restaurant},
    rules,
    schedule::{SeatingOn, load_seatings_on},
    text::Translated,
};

pub mod changes;
pub mod day;
pub mod events;
pub mod lifecycle;
pub mod manage;
pub mod privacy;
pub mod records;

id!(
    /// A Booking.
    BookingId
);

/// How long an AI Assistant's Booking holds its Tables before the Guest
/// confirms it by email.
const UNVERIFIED_FOR: SignedDuration = SignedDuration::from_mins(15);
/// A Pending Booking is declined automatically after this long…
pub(crate) const PENDING_FOR: SignedDuration = SignedDuration::from_hours(24);
/// …or this long before its Seating starts, whichever comes first…
pub(crate) const PENDING_UNTIL_BEFORE_SEATING: SignedDuration = SignedDuration::from_hours(2);
/// …but Staff always get at least this long to answer.
pub(crate) const PENDING_AT_LEAST: SignedDuration = SignedDuration::from_mins(30);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    Unverified,
    Pending,
    Confirmed,
    Cancelled,
    Declined,
    /// An Unverified Booking the Guest did not confirm in time.
    Expired,
}

impl Status {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Unverified => "unverified",
            Self::Pending => "pending",
            Self::Confirmed => "confirmed",
            Self::Cancelled => "cancelled",
            Self::Declined => "declined",
            Self::Expired => "expired",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        Some(match s {
            "unverified" => Self::Unverified,
            "pending" => Self::Pending,
            "confirmed" => Self::Confirmed,
            "cancelled" => Self::Cancelled,
            "declined" => Self::Declined,
            "expired" => Self::Expired,
            _ => return None,
        })
    }

    /// Whether the Booking still holds (or waits for) its Tables.
    pub fn is_active(self) -> bool {
        matches!(self, Self::Unverified | Self::Pending | Self::Confirmed)
    }
}

/// What happened on the night, recorded by Staff on a Confirmed Booking.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Outcome {
    Arrived,
    /// Frees the Booking's Tables for the rest of the Seating (Q79).
    NoShow,
}

impl Outcome {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Arrived => "arrived",
            Self::NoShow => "no_show",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "arrived" => Some(Self::Arrived),
            "no_show" => Some(Self::NoShow),
            _ => None,
        }
    }
}

/// The Seating a Booking is for, as it was when booked.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct BookedSeating {
    pub name: Translated,
    pub date: Date,
    pub starts: Timestamp,
    pub ends: Timestamp,
}

impl From<&SeatingOn> for BookedSeating {
    fn from(s: &SeatingOn) -> Self {
        Self {
            name: s.name.clone(),
            date: s.date,
            starts: s.starts,
            ends: s.ends,
        }
    }
}

/// Where a Guest booked from, when they booked themselves.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    /// The Booking Widget or a Booking Link.
    Widget,
    /// An AI Assistant through the public API: Unverified until the Guest
    /// confirms by email.
    AiAssistant,
}

/// A request for a Booking.
#[derive(Debug, Clone)]
pub struct NewBooking {
    /// The day of the Seating (a Seating belongs to the day it starts).
    pub date: Date,
    /// Wall-clock arrival time; before 06:00 means the next morning, in a
    /// Seating that runs past midnight.
    pub arrival: Time,
    pub party_size: i32,
    pub requested_area: Option<AreaId>,
    /// Required online: name, email and phone (Q78). Staff need only a name,
    /// or nothing for a walk-in.
    pub guest: Option<Details>,
    /// Defaults to the Restaurant's first language.
    pub language: Option<String>,
    pub note: Option<String>,
    /// Ignored for Staff.
    pub source: Source,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Booking {
    pub id: BookingId,
    pub status: Status,
    pub guest: Option<GuestId>,
    pub seating: BookedSeating,
    pub arrival_at: Timestamp,
    pub party_size: i32,
    pub requested_area: Option<AreaId>,
    /// Empty for a party too large for any Table, until Staff give it some.
    pub tables: Vec<TableId>,
    pub combination: Option<CombinationId>,
    /// Unverified: when it lapses; Pending: when it is declined automatically.
    pub expires_at: Option<Timestamp>,
    pub outcome: Option<Outcome>,
}

#[derive(Debug, thiserror::Error)]
pub enum BookingError {
    #[error("not allowed")]
    Forbidden,
    #[error("confirm who you are first: this is a Sensitive Action")]
    NeedsConfirmation,
    #[error("{0}")]
    Invalid(String),
    #[error(transparent)]
    Refused(#[from] Refusal),
    #[error("no Seating takes arrivals at that time")]
    NoSuchArrival,
    #[error("no fitting Table is free in that Seating")]
    Full,
    #[error("this Guest already has a Booking in that Seating")]
    AlreadyBooked,
    #[error("Booking not found")]
    NotFound,
    #[error("not possible for a Booking that is {0:?}")]
    NotNow(Status),
    #[error("too late: please contact the Restaurant")]
    TooLateToChange,
    /// A Guest's change to a Confirmed Booking that would need the
    /// Restaurant's approval: the Booking stays as it was (D3).
    #[error("this change needs the Restaurant's approval: please contact the Restaurant")]
    NeedsApproval,
    #[error("those Tables are no longer free")]
    TablesTaken,
    #[error(transparent)]
    Database(sqlx::Error),
}

impl From<sqlx::Error> for BookingError {
    fn from(e: sqlx::Error) -> Self {
        match e.as_database_error().and_then(|d| d.constraint()) {
            Some("bookings_one_per_seating") => Self::AlreadyBooked,
            Some("booking_holds_table_id_hold_period_excl") => Self::Full,
            _ => Self::Database(e),
        }
    }
}

impl From<SetupError> for BookingError {
    fn from(e: SetupError) -> Self {
        match e {
            SetupError::Database(e) => e.into(),
            other => Self::Invalid(other.to_string()),
        }
    }
}

impl From<GuestError> for BookingError {
    fn from(e: GuestError) -> Self {
        match e {
            GuestError::Invalid(msg) => Self::Invalid(msg),
            GuestError::Database(e) => e.into(),
        }
    }
}

/// Makes a Booking: Guests through the Booking Widget or an AI Assistant
/// (a public Actor), or Staff.
///
/// The Booking gets the Tables the availability engine assigns and holds them
/// for the whole Seating. Guests are held to the online rules: a Booking from
/// the Approval Threshold is Pending, one from an AI Assistant Unverified, and
/// a party larger than any Table is Pending without Tables (Q71). Staff
/// Bookings are Confirmed, with Tables if one fits.
pub async fn create_booking(
    db: &Db,
    actor: &Actor,
    new: NewBooking,
    now: Timestamp,
) -> Result<Booking, BookingError> {
    create(db, actor, new, now)
        .await
        .map(|(booking, _)| booking)
}

/// A Guest books themselves: like [`create_booking`] for the public Actor,
/// and also returns the token of the Guest's private link to the Booking.
pub async fn book_online(
    db: &Db,
    actor: &Actor,
    new: NewBooking,
    now: Timestamp,
) -> Result<(Booking, manage::ManageToken), BookingError> {
    if actor.who != Who::Public {
        return Err(BookingError::Forbidden);
    }
    let (booking, token) = create(db, actor, new, now).await?;
    Ok((booking, token.ok_or(BookingError::Forbidden)?))
}

/// What a Guest may choose on `date` for `party_size`: each Seating with its
/// arrival times and whether it can be booked, requested or is full.
pub async fn offers(
    db: &Db,
    actor: &Actor,
    date: Date,
    party_size: i32,
    area: Option<AreaId>,
    now: Timestamp,
) -> Result<Vec<SeatingAvailability>, BookingError> {
    let mut tx = db.begin(actor).await?;
    let restaurant = load_restaurant(&mut tx).await?;
    let tz = TimeZone::get(&restaurant.time_zone)
        .map_err(|_| BookingError::Invalid("the Restaurant's time zone is unknown".into()))?;
    let rules = rules::load(&mut tx).await?;
    let layout = load_layout(&mut tx).await?;
    let seatings = load_seatings_on(&mut tx, date).await?;
    let holds = active_holds(&mut tx, &seatings, None).await?;
    tx.commit().await?;
    let request = Request {
        party_size,
        area,
        channel: channel_of(actor),
        now: now.to_zoned_datetime(tz),
    };
    Ok(availability(&layout, &rules, &seatings, &holds, &request)?)
}

async fn create(
    db: &Db,
    actor: &Actor,
    new: NewBooking,
    now: Timestamp,
) -> Result<(Booking, Option<manage::ManageToken>), BookingError> {
    let channel = channel_of(actor);
    let mut tx = db.begin(actor).await?;

    // Bookings of one Restaurant and day are made one at a time, so the
    // availability below is still true when the holds are written. The
    // exclusion constraint on holds stays the last line of defence.
    lock_day(&mut tx, new.date).await?;

    let restaurant = load_restaurant(&mut tx).await?;
    let language = match new.language {
        Some(l) if restaurant.languages.contains(&l) => l,
        Some(l) => return Err(BookingError::Invalid(format!("{l:?} is not offered"))),
        None => restaurant.languages[0].clone(),
    };
    let place = find_place(
        &mut tx,
        &Wanted {
            channel,
            date: new.date,
            arrival: new.arrival,
            party_size: new.party_size,
            area: new.requested_area,
        },
        None,
        now,
    )
    .await?;

    let (guest, contact) = match (channel, &new.guest) {
        (Channel::Guest, None) => {
            return Err(BookingError::Invalid(
                "a name, email and phone number are required".into(),
            ));
        }
        (_, None) => (None, None),
        (_, Some(details)) => {
            let country = restaurant_country(&mut tx).await?;
            let contact = details.contact(&country)?;
            if channel == Channel::Guest && (contact.email.is_none() || contact.phone.is_none()) {
                return Err(BookingError::Invalid(
                    "a name, email and phone number are required".into(),
                ));
            }
            let guest = find_or_create(&mut tx, &contact, &language).await?;
            (Some(guest), Some(contact))
        }
    };

    let ai = channel == Channel::Guest && new.source == Source::AiAssistant;
    let (status, assignment) = settle(place.offer, channel, ai)?;
    let seating = place.seating;
    let expires_at = match status {
        Status::Unverified => Some(now + UNVERIFIED_FOR),
        Status::Pending => Some(lifecycle::pending_deadline(now, seating.starts)),
        _ => None,
    };
    let channel_name = match (channel, new.source) {
        (Channel::Staff, _) => "staff",
        (Channel::Guest, Source::Widget) => "online",
        (Channel::Guest, Source::AiAssistant) => "ai_assistant",
    };
    let note = new
        .note
        .as_deref()
        .map(str::trim)
        .filter(|n| !n.is_empty())
        .map(str::to_owned);
    if note.as_ref().is_some_and(|n| n.chars().count() > 1000) {
        return Err(BookingError::Invalid(
            "the note is longer than 1000 characters".into(),
        ));
    }

    let id = BookingId::new();
    sqlx::query(
        "INSERT INTO bookings (id, restaurant_id, guest_id, seating_date, seating_starts,
            seating_ends, arrival_at, party_size, requested_area_id, combination_id,
            status, channel, language, note, expires_at, seating_name,
            contact_name, contact_phone, contact_email)
         VALUES ($1, current_restaurant_id(), $2, $3::date, $4::timestamptz,
            $5::timestamptz, $6::timestamptz, $7, $8, $9, $10, $11, $12, $13,
            $14::timestamptz, $15, $16, $17, $18)",
    )
    .bind(id)
    .bind(guest)
    .bind(seating.date.to_string())
    .bind(seating.starts.to_string())
    .bind(seating.ends.to_string())
    .bind(place.arrival_at.to_string())
    .bind(new.party_size)
    .bind(new.requested_area)
    .bind(assignment.as_ref().and_then(|a| a.combination))
    .bind(status.as_str())
    .bind(channel_name)
    .bind(&language)
    .bind(&note)
    .bind(expires_at.map(|t| t.to_string()))
    .bind(sqlx::types::Json(&seating.name))
    .bind(contact.as_ref().map(|c| &c.name))
    .bind(contact.as_ref().and_then(|c| c.phone.as_ref()))
    .bind(contact.as_ref().and_then(|c| c.email.as_ref()))
    .execute(&mut *tx)
    .await?;
    // A Guest who books themselves, or whom Staff book with an email address,
    // gets a Manage Link (D40).
    let email = contact.as_ref().and_then(|c| c.email.as_deref());
    let manage = (channel == Channel::Guest || email.is_some()).then(manage::ManageToken::new);
    if let (Some(token), Some(contact)) = (&manage, &contact) {
        sqlx::query("UPDATE bookings SET manage_token_hash = $2 WHERE id = $1")
            .bind(id)
            .bind(token.hash())
            .execute(&mut *tx)
            .await?;
        events::keep_link(&mut tx, id, token, &contact.name, email).await?;
    }

    let tables = assignment
        .as_ref()
        .map(|a| a.tables.clone())
        .unwrap_or_default();
    hold(&mut tx, id, &tables, &seating).await?;
    lifecycle::by_agency(&mut tx, actor, "booking.created", id).await?;
    events::record(&mut tx, events::Event::Created, events::By::of(actor), id).await?;
    tx.commit().await?;

    let booking = Booking {
        id,
        status,
        guest,
        seating,
        arrival_at: place.arrival_at,
        party_size: new.party_size,
        requested_area: new.requested_area,
        tables,
        combination: assignment.and_then(|a| a.combination),
        expires_at,
        outcome: None,
    };
    Ok((booking, manage))
}

fn channel_of(actor: &Actor) -> Channel {
    match actor.who {
        Who::Public => Channel::Guest,
        Who::Member { .. } | Who::PairedDevice(_) | Who::Agency { .. } => Channel::Staff,
    }
}

/// What a Booking asks for.
pub(crate) struct Wanted {
    pub channel: Channel,
    pub date: Date,
    /// Wall clock; before 06:00 is the next morning.
    pub arrival: Time,
    pub party_size: i32,
    pub area: Option<AreaId>,
}

/// Where a Booking would go: its Seating, arrival and what the Seating offers.
pub(crate) struct Place {
    pub seating: BookedSeating,
    pub arrival_at: Timestamp,
    pub offer: Offer,
}

/// Runs the availability engine for `wanted`, ignoring the holds of
/// `except` (a Booking being changed), and picks the Seating that takes the
/// arrival: for Guests one of its offered arrival times, for Staff any time
/// in it. The caller holds the day's lock.
pub(crate) async fn find_place(
    tx: &mut Tx,
    wanted: &Wanted,
    except: Option<BookingId>,
    now: Timestamp,
) -> Result<Place, BookingError> {
    let restaurant = load_restaurant(tx).await?;
    let tz = TimeZone::get(&restaurant.time_zone)
        .map_err(|_| BookingError::Invalid("the Restaurant's time zone is unknown".into()))?;
    let rules = rules::load(tx).await?;
    let layout = load_layout(tx).await?;
    let seatings = load_seatings_on(tx, wanted.date).await?;
    let holds = active_holds(tx, &seatings, except).await?;
    let request = Request {
        party_size: wanted.party_size,
        area: wanted.area,
        channel: wanted.channel,
        now: now.to_zoned_datetime(tz.clone()),
    };
    let options = availability(&layout, &rules, &seatings, &holds, &request)?;

    let day = if wanted.arrival.hour() < 6 {
        wanted
            .date
            .tomorrow()
            .map_err(|_| BookingError::NoSuchArrival)?
    } else {
        wanted.date
    };
    let arrival_at = tz
        .to_ambiguous_timestamp(day.to_datetime(wanted.arrival))
        .compatible()
        .map_err(|_| BookingError::NoSuchArrival)?;
    let chosen = options
        .into_iter()
        .find(|o| match wanted.channel {
            Channel::Guest => o.arrival_times.contains(&arrival_at),
            // Staff may enter any time in the Seating, e.g. a walk-in at 19:07.
            Channel::Staff => o.seating.starts <= arrival_at && arrival_at < o.seating.ends,
        })
        .ok_or(BookingError::NoSuchArrival)?;
    Ok(Place {
        seating: BookedSeating::from(&chosen.seating),
        arrival_at,
        offer: chosen.offer,
    })
}

/// The status a Booking gets from what its Seating offers: Staff Bookings
/// are Confirmed; a Guest's is Pending from the Approval Threshold or when
/// too large for any Table (Q71), Unverified from an AI Assistant.
pub(crate) fn settle(
    offer: Offer,
    channel: Channel,
    ai_assistant: bool,
) -> Result<(Status, Option<Assignment>), BookingError> {
    Ok(match (offer, channel) {
        (Offer::Full, _) => return Err(BookingError::Full),
        (Offer::OnRequest, Channel::Guest) => (Status::Pending, None),
        (Offer::OnRequest, Channel::Staff) => (Status::Confirmed, None),
        (Offer::Tables { assignment, .. }, Channel::Staff) => (Status::Confirmed, Some(assignment)),
        (Offer::Tables { assignment, .. }, Channel::Guest) if ai_assistant => {
            (Status::Unverified, Some(assignment))
        }
        (
            Offer::Tables {
                assignment,
                needs_approval,
            },
            Channel::Guest,
        ) => {
            let status = if needs_approval {
                Status::Pending
            } else {
                Status::Confirmed
            };
            (status, Some(assignment))
        }
    })
}

/// Holds `tables` for the Booking's whole Seating.
pub(crate) async fn hold(
    tx: &mut Tx,
    id: BookingId,
    tables: &[TableId],
    seating: &BookedSeating,
) -> Result<(), sqlx::Error> {
    for table in tables {
        sqlx::query(
            "INSERT INTO booking_holds (restaurant_id, booking_id, table_id, hold_period)
             VALUES (current_restaurant_id(), $1, $2,
                     tstzrange($3::timestamptz, $4::timestamptz, '[)'))",
        )
        .bind(id)
        .bind(table)
        .bind(seating.starts.to_string())
        .bind(seating.ends.to_string())
        .execute(&mut **tx)
        .await?;
    }
    Ok(())
}

/// Changes to one Restaurant's Bookings for one day happen one at a time, so
/// what is read about free Tables stays true until the transaction ends.
async fn lock_day(tx: &mut Tx, date: Date) -> Result<(), sqlx::Error> {
    sqlx::query(
        "SELECT pg_advisory_xact_lock(hashtextextended(
            'bookings:' || current_restaurant_id()::text || ':' || $1, 0))",
    )
    .bind(date.to_string())
    .execute(&mut **tx)
    .await?;
    Ok(())
}

/// A timestamp read from Postgres as microseconds since 1970.
fn from_micros(us: i64) -> Result<Timestamp, BookingError> {
    Timestamp::from_microsecond(us)
        .map_err(|_| BookingError::Invalid("a time outside jiff's range".into()))
}

/// The active holds overlapping the given Seatings, but those of `except`.
async fn active_holds(
    tx: &mut Tx,
    seatings: &[SeatingOn],
    except: Option<BookingId>,
) -> Result<Vec<Hold>, BookingError> {
    let (Some(from), Some(until)) = (
        seatings.iter().map(|s| s.starts).min(),
        seatings.iter().map(|s| s.ends).max(),
    ) else {
        return Ok(vec![]);
    };
    let rows = sqlx::query_as::<_, (TableId, i64, i64)>(
        "SELECT table_id,
                (extract(epoch FROM lower(hold_period)) * 1000000)::int8,
                (extract(epoch FROM upper(hold_period)) * 1000000)::int8
         FROM booking_holds
         WHERE active AND hold_period && tstzrange($1::timestamptz, $2::timestamptz, '[)')
           AND booking_id IS DISTINCT FROM $3",
    )
    .bind(from.to_string())
    .bind(until.to_string())
    .bind(except)
    .fetch_all(&mut **tx)
    .await?;
    rows.into_iter()
        .map(|(table, starts, ends)| {
            Ok(Hold {
                table,
                starts: from_micros(starts)?,
                ends: from_micros(ends)?,
            })
        })
        .collect()
}

/// The Restaurant's country from its Profile, for reading phone numbers;
/// Belgium until one is set.
pub(crate) async fn restaurant_country(tx: &mut Tx) -> Result<String, BookingError> {
    let country: Option<String> =
        sqlx::query_scalar("SELECT country FROM restaurant_profiles WHERE country IS NOT NULL")
            .fetch_optional(&mut **tx)
            .await?;
    Ok(country.unwrap_or_else(|| "BE".into()))
}
