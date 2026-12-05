//! The emails a Guest gets about their Booking, in the Booking's language.

use jiff::tz::TimeZone;
use tablr_bookings::{Booking, Status, events::Event};
use tablr_restaurants::{layout::Restaurant, profile::Profile};

use crate::{layout::Content, words::Words};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum GuestEmail {
    /// The Booking is Confirmed.
    Confirmation,
    /// The Booking waits for the Restaurant's answer.
    RequestReceived,
    /// An AI Assistant booked: the Guest confirms from the link.
    PleaseConfirm,
}

impl GuestEmail {
    /// Which email, if any, an event tells the Guest; `status` is the
    /// Booking's just after it.
    pub fn after(event: Event, status: Status) -> Option<Self> {
        match (event, status) {
            (Event::Created, Status::Unverified) => Some(Self::PleaseConfirm),
            (Event::Created | Event::Verified, Status::Confirmed) => Some(Self::Confirmation),
            (Event::Created | Event::Verified, Status::Pending) => Some(Self::RequestReceived),
            _ => None,
        }
    }

    pub fn kind(self) -> &'static str {
        match self {
            Self::Confirmation => "guest.confirmation",
            Self::RequestReceived => "guest.request_received",
            Self::PleaseConfirm => "guest.please_confirm",
        }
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
}

/// The email's subject and content.
pub(crate) fn render<'a>(email: GuestEmail, a: &'a About<'a>) -> (String, Content<'a>) {
    let w = Words::of(a.language);
    let tz = TimeZone::get(&a.restaurant.time_zone).unwrap_or(TimeZone::UTC);
    let default_lang = a.restaurant.languages.first().map_or("fr", String::as_str);
    let translated = |t: &'a tablr_restaurants::text::Translated| {
        t.get(a.language, default_lang)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
    };
    let name = a.restaurant.name.as_str();

    let (subject, lead, button) = match email {
        GuestEmail::Confirmation => (
            (w.confirmation_subject)(name),
            vec![w.confirmation_lead.to_owned()],
            (w.manage, a.manage_link.to_owned()),
        ),
        GuestEmail::RequestReceived => (
            (w.request_subject)(name),
            vec![w.request_lead.to_owned()],
            (w.manage, a.manage_link.to_owned()),
        ),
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
                (w.confirm, a.manage_link.to_owned()),
            )
        }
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

    let mut notes = vec![];
    if email == GuestEmail::Confirmation {
        notes.extend(translated(&a.profile.confirmation_note).map(|n| (None, n)));
    }
    notes.extend(
        translated(&a.profile.cancellation_policy).map(|p| (Some(w.cancellation_policy), p)),
    );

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
            hello: (w.hello)(a.guest_name),
            lead,
            details,
            button: Some(button),
            notes,
            footer,
        },
    )
}
