//! The emails a Restaurant gets about its Bookings, in its first language:
//! what Guests did, requests to accept, and the morning summary. What Staff
//! do themselves is not emailed back to them.

use jiff::{Timestamp, civil::Date, tz::TimeZone};
use tablr_bookings::{
    Booking, Status,
    events::{By, Event},
};
use tablr_restaurants::{layout::Restaurant, text::Translated};

use crate::{layout::Content, settings::NotificationSettings, words::Words};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum RestaurantEmail {
    NewBooking,
    /// A Pending Booking: always sent, it needs an answer.
    Request,
    Changed,
    Cancelled,
    /// Nobody answered a request in time: Tablr declined it.
    DeclinedUnanswered,
    /// A request still waiting, an hour before Tablr declines it.
    RequestReminder,
}

impl RestaurantEmail {
    /// Which email, if any, an event sends the Restaurant, as it chose.
    pub fn after(
        event: Event,
        by: By,
        status: Status,
        chose: &NotificationSettings,
    ) -> Option<Self> {
        let email = match (event, by, status) {
            (Event::Created | Event::Verified, By::Guest, Status::Pending) => Self::Request,
            (Event::Created | Event::Verified, By::Guest, Status::Confirmed) => Self::NewBooking,
            (Event::Changed, By::Guest, Status::Pending | Status::Confirmed) => Self::Changed,
            (Event::Cancelled, By::Guest, Status::Cancelled) => Self::Cancelled,
            (Event::Declined, By::Tablr, Status::Declined) => Self::DeclinedUnanswered,
            _ => return None,
        };
        let wanted = match email {
            Self::NewBooking => chose.new_bookings,
            Self::Changed => chose.changes,
            Self::Cancelled => chose.cancellations,
            Self::Request | Self::DeclinedUnanswered | Self::RequestReminder => true,
        };
        wanted.then_some(email)
    }

    pub fn kind(self) -> &'static str {
        match self {
            Self::NewBooking => "restaurant.new_booking",
            Self::Request => "restaurant.request",
            Self::Changed => "restaurant.changed",
            Self::Cancelled => "restaurant.cancelled",
            Self::DeclinedUnanswered => "restaurant.declined_unanswered",
            Self::RequestReminder => "restaurant.request_reminder",
        }
    }
}

/// The Restaurant's words in one language.
struct StaffWords {
    new_booking: &'static str,
    request: &'static str,
    changed: &'static str,
    cancelled: &'static str,
    declined: &'static str,
    request_reminder: &'static str,
    request_lead: fn(&str) -> String,
    declined_lead: &'static str,
    changed_lead: &'static str,
    cancelled_lead: &'static str,
    online: &'static str,
    ai_assistant: &'static str,
    note: &'static str,
    open: &'static str,
    reply: &'static str,
    to_accept: &'static str,
    bookings: fn(usize) -> String,
    summary_subject: fn(&str, &str) -> String,
    waiting: fn(usize) -> String,
}

impl StaffWords {
    fn of(lang: &str) -> &'static StaffWords {
        match lang {
            "nl" => &NL,
            "en" => &EN,
            "de" => &DE,
            _ => &FR,
        }
    }
}

static FR: StaffWords = StaffWords {
    new_booking: "Nouvelle réservation",
    request: "Demande à accepter",
    changed: "Réservation modifiée",
    cancelled: "Réservation annulée",
    declined: "Demande refusée faute de réponse",
    request_reminder: "Rappel : demande à accepter",
    request_lead: |deadline| {
        format!(
            "Cette demande attend votre réponse. Sans réponse avant {deadline}, elle sera refusée automatiquement et le client prévenu."
        )
    },
    declined_lead: "Personne n'a répondu à temps : la demande a été refusée et le client prévenu.",
    changed_lead: "Le client a modifié sa réservation. Voici les nouveaux détails :",
    cancelled_lead: "Le client a annulé sa réservation. La table est libérée.",
    online: "Réservée en ligne",
    ai_assistant: "Réservée via un assistant IA, confirmée par le client",
    note: "Note du client",
    open: "Ouvrir Tablr",
    reply: "Répondez à cet e-mail pour écrire au client.",
    to_accept: "à accepter",
    bookings: |n| {
        if n == 1 {
            "1 réservation".into()
        } else {
            format!("{n} réservations")
        }
    },
    summary_subject: |r, what| format!("Aujourd'hui chez {r} : {what}"),
    waiting: |n| {
        if n == 1 {
            "1 demande attend votre réponse.".into()
        } else {
            format!("{n} demandes attendent votre réponse.")
        }
    },
};

static NL: StaffWords = StaffWords {
    new_booking: "Nieuwe reservering",
    request: "Aanvraag te aanvaarden",
    changed: "Reservering gewijzigd",
    cancelled: "Reservering geannuleerd",
    declined: "Aanvraag geweigerd zonder antwoord",
    request_reminder: "Herinnering: aanvraag te aanvaarden",
    request_lead: |deadline| {
        format!(
            "Deze aanvraag wacht op uw antwoord. Zonder antwoord vóór {deadline} wordt ze automatisch geweigerd en de klant verwittigd."
        )
    },
    declined_lead: "Niemand heeft op tijd geantwoord: de aanvraag werd geweigerd en de klant verwittigd.",
    changed_lead: "De klant heeft de reservering gewijzigd. Dit zijn de nieuwe gegevens:",
    cancelled_lead: "De klant heeft de reservering geannuleerd. De tafel is weer vrij.",
    online: "Online gereserveerd",
    ai_assistant: "Gereserveerd via een AI-assistent, bevestigd door de klant",
    note: "Opmerking van de klant",
    open: "Tablr openen",
    reply: "Beantwoord deze e-mail om de klant te schrijven.",
    to_accept: "te aanvaarden",
    bookings: |n| {
        if n == 1 {
            "1 reservering".into()
        } else {
            format!("{n} reserveringen")
        }
    },
    summary_subject: |r, what| format!("Vandaag bij {r}: {what}"),
    waiting: |n| {
        if n == 1 {
            "1 aanvraag wacht op uw antwoord.".into()
        } else {
            format!("{n} aanvragen wachten op uw antwoord.")
        }
    },
};

static EN: StaffWords = StaffWords {
    new_booking: "New booking",
    request: "Request to accept",
    changed: "Booking changed",
    cancelled: "Booking cancelled",
    declined: "Request declined: no answer",
    request_reminder: "Reminder: request to accept",
    request_lead: |deadline| {
        format!(
            "This request is waiting for your answer. Without an answer before {deadline}, it will be declined automatically and the guest told."
        )
    },
    declined_lead: "Nobody answered in time: the request was declined and the guest told.",
    changed_lead: "The guest changed their booking. Here are the new details:",
    cancelled_lead: "The guest cancelled their booking. The table is free again.",
    online: "Booked online",
    ai_assistant: "Booked through an AI assistant, confirmed by the guest",
    note: "Guest's note",
    open: "Open Tablr",
    reply: "Reply to this email to write to the guest.",
    to_accept: "to accept",
    bookings: |n| {
        if n == 1 {
            "1 booking".into()
        } else {
            format!("{n} bookings")
        }
    },
    summary_subject: |r, what| format!("Today at {r}: {what}"),
    waiting: |n| {
        if n == 1 {
            "1 request is waiting for your answer.".into()
        } else {
            format!("{n} requests are waiting for your answer.")
        }
    },
};

static DE: StaffWords = StaffWords {
    new_booking: "Neue Reservierung",
    request: "Anfrage zu bestätigen",
    changed: "Reservierung geändert",
    cancelled: "Reservierung storniert",
    declined: "Anfrage ohne Antwort abgelehnt",
    request_reminder: "Erinnerung: Anfrage zu bestätigen",
    request_lead: |deadline| {
        format!(
            "Diese Anfrage wartet auf Ihre Antwort. Ohne Antwort vor {deadline} wird sie automatisch abgelehnt und der Gast informiert."
        )
    },
    declined_lead: "Niemand hat rechtzeitig geantwortet: Die Anfrage wurde abgelehnt und der Gast informiert.",
    changed_lead: "Der Gast hat die Reservierung geändert. Hier sind die neuen Angaben:",
    cancelled_lead: "Der Gast hat die Reservierung storniert. Der Tisch ist wieder frei.",
    online: "Online reserviert",
    ai_assistant: "Über einen KI-Assistenten reserviert, vom Gast bestätigt",
    note: "Notiz des Gastes",
    open: "Tablr öffnen",
    reply: "Antworten Sie auf diese E-Mail, um dem Gast zu schreiben.",
    to_accept: "zu bestätigen",
    bookings: |n| {
        if n == 1 {
            "1 Reservierung".into()
        } else {
            format!("{n} Reservierungen")
        }
    },
    summary_subject: |r, what| format!("Heute bei {r}: {what}"),
    waiting: |n| {
        if n == 1 {
            "1 Anfrage wartet auf Ihre Antwort.".into()
        } else {
            format!("{n} Anfragen warten auf Ihre Antwort.")
        }
    },
};

/// Who booked, as given for the Booking.
pub(crate) struct Booker {
    pub name: String,
    pub phone: Option<String>,
    pub email: Option<String>,
    pub note: Option<String>,
    /// `online`, `ai_assistant` or `staff`.
    pub channel: String,
}

fn language(r: &Restaurant) -> &str {
    r.languages.first().map_or("fr", String::as_str)
}

fn seating_name(name: &Translated, r: &Restaurant) -> String {
    let lang = language(r);
    name.get(lang, lang).unwrap_or_default().to_owned()
}

/// An email about one Booking: its subject and content.
pub(crate) fn render_booking<'a>(
    email: RestaurantEmail,
    r: &'a Restaurant,
    b: &Booking,
    who: &Booker,
    app_link: &str,
) -> (String, Content<'a>) {
    let lang = language(r);
    let (w, s) = (Words::of(lang), StaffWords::of(lang));
    let tz = TimeZone::get(&r.time_zone).unwrap_or(TimeZone::UTC);
    let when = format!(
        "{} {}",
        w.date(b.arrival_at, &tz),
        (w.at)(&w.time(b.arrival_at, &tz))
    );
    let title = match email {
        RestaurantEmail::NewBooking => s.new_booking,
        RestaurantEmail::Request => s.request,
        RestaurantEmail::Changed => s.changed,
        RestaurantEmail::Cancelled => s.cancelled,
        RestaurantEmail::DeclinedUnanswered => s.declined,
        RestaurantEmail::RequestReminder => s.request_reminder,
    };
    let subject = format!(
        "{title} – {}, {when}, {}",
        who.name,
        (w.people)(b.party_size)
    );
    let deadline = |at: Timestamp| format!("{} {}", w.date(at, &tz), (w.at)(&w.time(at, &tz)));
    let lead = match email {
        RestaurantEmail::NewBooking => vec![],
        RestaurantEmail::Request | RestaurantEmail::RequestReminder => {
            vec![(s.request_lead)(
                &b.expires_at.map(deadline).unwrap_or_default(),
            )]
        }
        RestaurantEmail::Changed => vec![s.changed_lead.to_owned()],
        RestaurantEmail::Cancelled => vec![s.cancelled_lead.to_owned()],
        RestaurantEmail::DeclinedUnanswered => vec![s.declined_lead.to_owned()],
    };

    let mut details = vec![
        who.name.clone(),
        format!("{when} · {}", (w.people)(b.party_size)),
        seating_name(&b.seating.name, r),
    ];
    details.extend(who.phone.clone());
    details.extend(who.email.clone());
    match who.channel.as_str() {
        "online" => details.push(s.online.to_owned()),
        "ai_assistant" => details.push(s.ai_assistant.to_owned()),
        _ => {}
    }
    let notes = who
        .note
        .clone()
        .map(|n| vec![(Some(s.note), n)])
        .unwrap_or_default();
    let footer = if who.email.is_some() {
        vec![s.reply.to_owned()]
    } else {
        vec![]
    };
    (
        subject,
        Content {
            restaurant: &r.name,
            hello: None,
            lead,
            details,
            button: Some((s.open, app_link.to_owned())),
            notes,
            footer,
        },
    )
}

/// One Booking in the morning summary.
pub(crate) struct SummaryLine {
    pub seating: Translated,
    pub arrival_at: Timestamp,
    pub name: Option<String>,
    pub party_size: i32,
    pub pending: bool,
    pub note: Option<String>,
}

/// The day's Bookings, by Seating and arrival, or nothing on a day without.
pub(crate) fn render_summary<'a>(
    r: &'a Restaurant,
    today: Date,
    lines: &[SummaryLine],
    app_link: &str,
) -> Option<(String, Content<'a>)> {
    if lines.is_empty() {
        return None;
    }
    let lang = language(r);
    let (w, s) = (Words::of(lang), StaffWords::of(lang));
    let tz = TimeZone::get(&r.time_zone).unwrap_or(TimeZone::UTC);
    let guests: i32 = lines.iter().map(|l| l.party_size).sum();
    let what = format!("{}, {}", (s.bookings)(lines.len()), (w.people)(guests));
    let subject = (s.summary_subject)(&r.name, &what);

    let noon = tz
        .to_ambiguous_timestamp(today.to_datetime(jiff::civil::time(12, 0, 0, 0)))
        .compatible()
        .unwrap_or(Timestamp::UNIX_EPOCH);
    let mut lead = vec![w.date(noon, &tz)];
    let pending = lines.iter().filter(|l| l.pending).count();
    if pending > 0 {
        lead.push((s.waiting)(pending));
    }

    // One block per Seating, in the order they start, its name first.
    let mut seatings: Vec<(String, Vec<String>)> = vec![];
    for l in lines {
        let name = seating_name(&l.seating, r);
        if seatings.last().is_none_or(|(n, _)| *n != name) {
            seatings.push((name, vec![]));
        }
        let mut line = format!(
            "{} · {} · {}",
            w.time(l.arrival_at, &tz),
            l.name.as_deref().unwrap_or("—"),
            (w.people)(l.party_size)
        );
        if l.pending {
            line.push_str(&format!(" · {}", s.to_accept));
        }
        if let Some(note) = &l.note {
            line.push_str(&format!(" · « {note} »"));
        }
        if let Some((_, block)) = seatings.last_mut() {
            block.push(line);
        }
    }
    let notes = seatings
        .into_iter()
        .map(|(name, block)| (None, format!("{name}\n{}", block.join("\n"))))
        .collect();

    Some((
        subject,
        Content {
            restaurant: &r.name,
            hello: None,
            lead,
            details: vec![],
            button: Some((s.open, app_link.to_owned())),
            notes,
            footer: vec![],
        },
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn restaurants_hear_what_guests_did_as_they_chose() {
        use RestaurantEmail::*;
        let all = NotificationSettings::default();
        let quiet = NotificationSettings {
            new_bookings: false,
            changes: false,
            cancellations: false,
            ..all.clone()
        };
        let cases = [
            (
                Event::Created,
                By::Guest,
                Status::Confirmed,
                Some(NewBooking),
                None,
            ),
            (
                Event::Created,
                By::Guest,
                Status::Pending,
                Some(Request),
                Some(Request),
            ),
            (Event::Created, By::Guest, Status::Unverified, None, None),
            (
                Event::Verified,
                By::Guest,
                Status::Confirmed,
                Some(NewBooking),
                None,
            ),
            (
                Event::Verified,
                By::Guest,
                Status::Pending,
                Some(Request),
                Some(Request),
            ),
            (Event::Created, By::Staff, Status::Confirmed, None, None),
            (
                Event::Changed,
                By::Guest,
                Status::Confirmed,
                Some(Changed),
                None,
            ),
            (Event::Changed, By::Staff, Status::Confirmed, None, None),
            (
                Event::Cancelled,
                By::Guest,
                Status::Cancelled,
                Some(Cancelled),
                None,
            ),
            (Event::Cancelled, By::Staff, Status::Cancelled, None, None),
            (
                Event::Declined,
                By::Tablr,
                Status::Declined,
                Some(DeclinedUnanswered),
                Some(DeclinedUnanswered),
            ),
            (Event::Declined, By::Staff, Status::Declined, None, None),
            (Event::Expired, By::Tablr, Status::Expired, None, None),
        ];
        for (event, by, status, everything, nothing_optional) in cases {
            assert_eq!(
                RestaurantEmail::after(event, by, status, &all),
                everything,
                "{event:?} {by:?}"
            );
            assert_eq!(
                RestaurantEmail::after(event, by, status, &quiet),
                nothing_optional,
                "{event:?} {by:?}, quiet"
            );
        }
    }
}
