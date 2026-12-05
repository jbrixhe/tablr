//! The emails a Guest gets about their Booking, in the Booking's language.

use jiff::tz::TimeZone;
use tablr_bookings::{
    Booking, Status,
    events::{By, Event},
};
use tablr_restaurants::{layout::Restaurant, profile::Profile, text::Translated};

use crate::{layout::Content, words::Words};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum GuestEmail {
    /// The Booking is Confirmed.
    Confirmation,
    /// The Booking waits for the Restaurant's answer.
    RequestReceived,
    /// An AI Assistant booked: the Guest confirms from the link.
    PleaseConfirm,
    /// The Restaurant accepted a Pending Booking.
    Accepted,
    /// The Restaurant declined it, or did not answer in time.
    Declined,
    /// The Guest cancelled: a receipt.
    CancelledByGuest,
    CancelledByRestaurant,
    /// The Guest changed it: a receipt with the new details.
    ChangedByGuest,
    ChangedByRestaurant,
    /// An AI Assistant's Booking the Guest did not confirm in time.
    Expired,
    /// A day before the Guest comes.
    Reminder,
}

impl GuestEmail {
    /// Which email, if any, an event tells the Guest; `status` is the
    /// Booking's just after it.
    pub fn after(event: Event, by: By, status: Status) -> Option<Self> {
        Some(match (event, by, status) {
            (Event::Created, _, Status::Unverified) => Self::PleaseConfirm,
            (Event::Created | Event::Verified, _, Status::Confirmed) => Self::Confirmation,
            (Event::Created | Event::Verified, _, Status::Pending) => Self::RequestReceived,
            (Event::Confirmed, _, Status::Confirmed) => Self::Accepted,
            (Event::Declined, _, Status::Declined) => Self::Declined,
            (Event::Cancelled, By::Guest, Status::Cancelled) => Self::CancelledByGuest,
            (Event::Cancelled, _, Status::Cancelled) => Self::CancelledByRestaurant,
            // A change to an Unverified Booking waits for the Guest to confirm it.
            (Event::Changed, _, Status::Unverified) => return None,
            (Event::Changed, By::Guest, _) => Self::ChangedByGuest,
            (Event::Changed, _, _) => Self::ChangedByRestaurant,
            (Event::Expired, _, Status::Expired) => Self::Expired,
            _ => return None,
        })
    }

    pub fn kind(self) -> &'static str {
        match self {
            Self::Confirmation => "guest.confirmation",
            Self::RequestReceived => "guest.request_received",
            Self::PleaseConfirm => "guest.please_confirm",
            Self::Accepted => "guest.accepted",
            Self::Declined => "guest.declined",
            Self::CancelledByGuest => "guest.cancelled_by_guest",
            Self::CancelledByRestaurant => "guest.cancelled_by_restaurant",
            Self::ChangedByGuest => "guest.changed_by_guest",
            Self::ChangedByRestaurant => "guest.changed_by_restaurant",
            Self::Expired => "guest.expired",
            Self::Reminder => "guest.reminder",
        }
    }

    /// Whether the Booking is over: the email offers to book again instead
    /// of the Manage Link.
    fn ends_booking(self) -> bool {
        matches!(
            self,
            Self::Declined | Self::CancelledByGuest | Self::CancelledByRestaurant | Self::Expired
        )
    }
}

/// What an email about a Booking says.
pub(crate) struct About<'a> {
    pub restaurant: &'a Restaurant,
    pub profile: &'a Profile,
    pub booking: &'a Booking,
    pub guest_name: &'a str,
    pub language: &'a str,
    pub manage_link: &'a str,
    /// The Restaurant's Booking Link, in the Guest's language.
    pub booking_link: &'a str,
}

/// The email's subject and content.
pub(crate) fn render<'a>(email: GuestEmail, a: &'a About<'a>) -> (String, Content<'a>) {
    let w = Words::of(a.language);
    let tz = TimeZone::get(&a.restaurant.time_zone).unwrap_or(TimeZone::UTC);
    let default_lang = a.restaurant.languages.first().map_or("fr", String::as_str);
    let translated = |t: &'a Translated| {
        t.get(a.language, default_lang)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
    };
    let name = a.restaurant.name.as_str();
    let line = |s: &str| vec![s.to_owned()];

    let (subject, lead) = match email {
        GuestEmail::Confirmation => ((w.confirmation_subject)(name), line(w.confirmation_lead)),
        GuestEmail::RequestReceived => ((w.request_subject)(name), line(w.request_lead)),
        GuestEmail::PleaseConfirm => {
            let until = a
                .booking
                .expires_at
                .map(|t| w.time(t, &tz))
                .unwrap_or_default();
            (
                (w.please_confirm_subject)(name),
                vec![
                    (w.please_confirm_lead)(&until),
                    w.please_confirm_ignore.to_owned(),
                ],
            )
        }
        GuestEmail::Accepted => ((w.confirmation_subject)(name), line(w.accepted_lead)),
        GuestEmail::Declined => ((w.declined_subject)(name), line(w.declined_lead)),
        GuestEmail::CancelledByGuest => {
            ((w.cancelled_subject)(name), line(w.cancelled_by_guest_lead))
        }
        GuestEmail::CancelledByRestaurant => (
            (w.cancelled_subject)(name),
            line(w.cancelled_by_restaurant_lead),
        ),
        GuestEmail::ChangedByGuest => ((w.changed_subject)(name), line(w.changed_by_guest_lead)),
        GuestEmail::ChangedByRestaurant => (
            (w.changed_subject)(name),
            line(w.changed_by_restaurant_lead),
        ),
        GuestEmail::Expired => ((w.expired_subject)(name), line(w.expired_lead)),
        GuestEmail::Reminder => ((w.reminder_subject)(name), line(w.reminder_lead)),
    };
    let button = if email.ends_booking() {
        (w.book_again, a.booking_link.to_owned())
    } else if email == GuestEmail::PleaseConfirm {
        (w.confirm, a.manage_link.to_owned())
    } else {
        (w.manage, a.manage_link.to_owned())
    };

    let b = a.booking;
    let mut details = vec![
        w.date(b.arrival_at, &tz),
        format!(
            "{} · {}",
            (w.at)(&w.time(b.arrival_at, &tz)),
            (w.people)(b.party_size)
        ),
    ];
    details.extend(translated(&b.seating.name));
    // A change that left the Booking waiting says so.
    if matches!(
        email,
        GuestEmail::ChangedByGuest | GuestEmail::ChangedByRestaurant
    ) && b.status == Status::Pending
    {
        details.push(w.awaiting_answer.to_owned());
    }

    let mut notes = vec![];
    if matches!(email, GuestEmail::Confirmation | GuestEmail::Accepted) {
        notes.extend(translated(&a.profile.confirmation_note).map(|n| (None, n)));
    }
    if !email.ends_booking() {
        notes.extend(
            translated(&a.profile.cancellation_policy).map(|p| (Some(w.cancellation_policy), p)),
        );
    }

    let mut footer = vec![];
    if let Some(addr) = &a.profile.address {
        footer.push(format!("{}, {} {}", addr.street, addr.postcode, addr.city));
    }
    footer.extend(a.profile.phone.clone());
    if a.profile.email.is_some() {
        footer.push(w.reply.to_owned());
    }

    (
        subject,
        Content {
            restaurant: name,
            hello: Some((w.hello)(a.guest_name)),
            lead,
            details,
            button: Some(button),
            notes,
            footer,
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_event_tells_the_guest_what_happened() {
        use GuestEmail::*;
        let cases = [
            (
                Event::Created,
                By::Guest,
                Status::Confirmed,
                Some(Confirmation),
            ),
            (
                Event::Created,
                By::Staff,
                Status::Confirmed,
                Some(Confirmation),
            ),
            (
                Event::Created,
                By::Guest,
                Status::Pending,
                Some(RequestReceived),
            ),
            (
                Event::Created,
                By::Guest,
                Status::Unverified,
                Some(PleaseConfirm),
            ),
            (
                Event::Verified,
                By::Guest,
                Status::Confirmed,
                Some(Confirmation),
            ),
            (
                Event::Verified,
                By::Guest,
                Status::Pending,
                Some(RequestReceived),
            ),
            (
                Event::Confirmed,
                By::Staff,
                Status::Confirmed,
                Some(Accepted),
            ),
            (Event::Declined, By::Staff, Status::Declined, Some(Declined)),
            (Event::Declined, By::Tablr, Status::Declined, Some(Declined)),
            (
                Event::Cancelled,
                By::Guest,
                Status::Cancelled,
                Some(CancelledByGuest),
            ),
            (
                Event::Cancelled,
                By::Staff,
                Status::Cancelled,
                Some(CancelledByRestaurant),
            ),
            (
                Event::Changed,
                By::Guest,
                Status::Confirmed,
                Some(ChangedByGuest),
            ),
            (
                Event::Changed,
                By::Guest,
                Status::Pending,
                Some(ChangedByGuest),
            ),
            (
                Event::Changed,
                By::Staff,
                Status::Confirmed,
                Some(ChangedByRestaurant),
            ),
            (Event::Changed, By::Guest, Status::Unverified, None),
            (Event::Expired, By::Tablr, Status::Expired, Some(Expired)),
        ];
        for (event, by, status, expected) in cases {
            assert_eq!(
                GuestEmail::after(event, by, status),
                expected,
                "{event:?} by {by:?}, now {status:?}"
            );
        }
    }
}
