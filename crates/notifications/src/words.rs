//! The emails' words in each language a Restaurant may offer: French, Dutch,
//! English and German. Unknown languages fall back to French.

use jiff::{Timestamp, tz::TimeZone};

/// One language's words.
pub(crate) struct Words {
    pub hello: fn(&str) -> String,
    pub people: fn(i32) -> String,
    pub at: fn(&str) -> String,
    weekdays: [&'static str; 7],
    months: [&'static str; 12],
    date: fn(&str, i8, &str, i16) -> String,

    pub confirmation_subject: fn(&str) -> String,
    pub confirmation_lead: &'static str,
    pub request_subject: fn(&str) -> String,
    pub request_lead: &'static str,
    pub please_confirm_subject: fn(&str) -> String,
    pub please_confirm_lead: fn(&str) -> String,
    pub please_confirm_ignore: &'static str,
    pub accepted_lead: &'static str,
    pub declined_subject: fn(&str) -> String,
    pub declined_lead: &'static str,
    pub cancelled_subject: fn(&str) -> String,
    pub cancelled_by_guest_lead: &'static str,
    pub cancelled_by_restaurant_lead: &'static str,
    pub changed_subject: fn(&str) -> String,
    pub changed_by_guest_lead: &'static str,
    pub changed_by_restaurant_lead: &'static str,
    pub awaiting_answer: &'static str,
    pub expired_subject: fn(&str) -> String,
    pub expired_lead: &'static str,
    pub reminder_subject: fn(&str) -> String,
    pub reminder_lead: &'static str,
    pub book_again: &'static str,

    pub manage: &'static str,
    pub confirm: &'static str,
    pub cancellation_policy: &'static str,
    pub reply: &'static str,
}

impl Words {
    pub fn of(lang: &str) -> &'static Words {
        match lang {
            "nl" => &NL,
            "en" => &EN,
            "de" => &DE,
            _ => &FR,
        }
    }

    /// "samedi 19 décembre 2026", in the Restaurant's time zone.
    pub fn date(&self, at: Timestamp, tz: &TimeZone) -> String {
        let d = at.to_zoned_datetime(tz.clone()).date();
        // Monday is 0; months count from 1.
        let weekday = self.weekdays[d.weekday().to_monday_zero_offset() as usize];
        let month = self.months[(d.month() - 1) as usize];
        (self.date)(weekday, d.day(), month, d.year())
    }

    /// "20:00", in the Restaurant's time zone.
    pub fn time(&self, at: Timestamp, tz: &TimeZone) -> String {
        at.to_zoned_datetime(tz.clone())
            .strftime("%H:%M")
            .to_string()
    }
}

static FR: Words = Words {
    hello: |name| format!("Bonjour {name},"),
    people: |n| {
        if n == 1 {
            "1 personne".into()
        } else {
            format!("{n} personnes")
        }
    },
    at: |time| format!("à {time}"),
    weekdays: [
        "lundi", "mardi", "mercredi", "jeudi", "vendredi", "samedi", "dimanche",
    ],
    months: [
        "janvier",
        "février",
        "mars",
        "avril",
        "mai",
        "juin",
        "juillet",
        "août",
        "septembre",
        "octobre",
        "novembre",
        "décembre",
    ],
    date: |w, d, m, y| format!("{w} {d} {m} {y}"),
    confirmation_subject: |r| format!("Votre réservation chez {r} est confirmée"),
    confirmation_lead: "Votre table est réservée. À bientôt !",
    request_subject: |r| format!("Votre demande de réservation chez {r}"),
    request_lead: "Merci ! Le restaurant doit encore accepter votre demande. Vous recevrez un e-mail dès qu'il aura répondu.",
    please_confirm_subject: |r| format!("Confirmez votre réservation chez {r}"),
    please_confirm_lead: |until| {
        format!(
            "Un assistant IA a fait cette réservation à votre nom. Confirmez-la avant {until}, sinon elle sera annulée et la table libérée."
        )
    },
    please_confirm_ignore: "Vous n'avez rien demandé ? Ignorez cet e-mail : la réservation s'annulera d'elle-même.",
    accepted_lead: "Bonne nouvelle : le restaurant a accepté votre demande. À bientôt !",
    declined_subject: |r| format!("Votre demande chez {r} n'a pas pu être acceptée"),
    declined_lead: "Nous sommes désolés : le restaurant ne peut pas vous accueillir à ce moment-là.",
    cancelled_subject: |r| format!("Votre réservation chez {r} est annulée"),
    cancelled_by_guest_lead: "Votre réservation est bien annulée.",
    cancelled_by_restaurant_lead: "Nous sommes désolés : le restaurant a dû annuler votre réservation. Pour toute question, contactez-le directement.",
    changed_subject: |r| format!("Votre réservation chez {r} a été modifiée"),
    changed_by_guest_lead: "Votre modification est enregistrée. Voici votre réservation :",
    changed_by_restaurant_lead: "Le restaurant a modifié votre réservation. Voici les nouveaux détails :",
    awaiting_answer: "En attente de la réponse du restaurant",
    expired_subject: |r| format!("Votre réservation chez {r} n'a pas été confirmée"),
    expired_lead: "La réservation faite à votre nom n'a pas été confirmée à temps : elle est annulée et la table libérée.",
    reminder_subject: |r| format!("Rappel : votre réservation chez {r}"),
    reminder_lead: "Nous nous réjouissons de vous accueillir. Un empêchement ? Modifiez ou annulez votre réservation ci-dessous.",
    book_again: "Réserver une autre date",
    manage: "Modifier ou annuler",
    confirm: "Confirmer ma réservation",
    cancellation_policy: "Conditions d'annulation",
    reply: "Répondez à cet e-mail pour écrire au restaurant.",
};

static NL: Words = Words {
    hello: |name| format!("Hallo {name},"),
    people: |n| {
        if n == 1 {
            "1 persoon".into()
        } else {
            format!("{n} personen")
        }
    },
    at: |time| format!("om {time}"),
    weekdays: [
        "maandag",
        "dinsdag",
        "woensdag",
        "donderdag",
        "vrijdag",
        "zaterdag",
        "zondag",
    ],
    months: [
        "januari",
        "februari",
        "maart",
        "april",
        "mei",
        "juni",
        "juli",
        "augustus",
        "september",
        "oktober",
        "november",
        "december",
    ],
    date: |w, d, m, y| format!("{w} {d} {m} {y}"),
    confirmation_subject: |r| format!("Uw reservering bij {r} is bevestigd"),
    confirmation_lead: "Uw tafel is gereserveerd. Tot binnenkort!",
    request_subject: |r| format!("Uw reserveringsaanvraag bij {r}"),
    request_lead: "Bedankt! Het restaurant moet uw aanvraag nog aanvaarden. U krijgt een e-mail zodra het heeft geantwoord.",
    please_confirm_subject: |r| format!("Bevestig uw reservering bij {r}"),
    please_confirm_lead: |until| {
        format!(
            "Een AI-assistent heeft deze reservering op uw naam gemaakt. Bevestig ze vóór {until}, anders wordt ze geannuleerd en komt de tafel weer vrij."
        )
    },
    please_confirm_ignore: "Niets aangevraagd? Negeer deze e-mail: de reservering vervalt vanzelf.",
    accepted_lead: "Goed nieuws: het restaurant heeft uw aanvraag aanvaard. Tot binnenkort!",
    declined_subject: |r| format!("Uw aanvraag bij {r} kon niet worden aanvaard"),
    declined_lead: "Het spijt ons: het restaurant kan u op dat moment niet ontvangen.",
    cancelled_subject: |r| format!("Uw reservering bij {r} is geannuleerd"),
    cancelled_by_guest_lead: "Uw reservering is geannuleerd.",
    cancelled_by_restaurant_lead: "Het spijt ons: het restaurant heeft uw reservering moeten annuleren. Neem voor vragen rechtstreeks contact op met het restaurant.",
    changed_subject: |r| format!("Uw reservering bij {r} is gewijzigd"),
    changed_by_guest_lead: "Uw wijziging is opgeslagen. Dit is uw reservering:",
    changed_by_restaurant_lead: "Het restaurant heeft uw reservering gewijzigd. Dit zijn de nieuwe gegevens:",
    awaiting_answer: "Wacht op het antwoord van het restaurant",
    expired_subject: |r| format!("Uw reservering bij {r} werd niet bevestigd"),
    expired_lead: "De reservering op uw naam werd niet op tijd bevestigd: ze is geannuleerd en de tafel is weer vrij.",
    reminder_subject: |r| format!("Herinnering: uw reservering bij {r}"),
    reminder_lead: "We kijken ernaar uit u te ontvangen. Kunt u toch niet komen? Wijzig of annuleer uw reservering hieronder.",
    book_again: "Een andere datum reserveren",
    manage: "Wijzigen of annuleren",
    confirm: "Mijn reservering bevestigen",
    cancellation_policy: "Annuleringsvoorwaarden",
    reply: "Beantwoord deze e-mail om het restaurant te schrijven.",
};

static EN: Words = Words {
    hello: |name| format!("Hello {name},"),
    people: |n| {
        if n == 1 {
            "1 person".into()
        } else {
            format!("{n} people")
        }
    },
    at: |time| format!("at {time}"),
    weekdays: [
        "Monday",
        "Tuesday",
        "Wednesday",
        "Thursday",
        "Friday",
        "Saturday",
        "Sunday",
    ],
    months: [
        "January",
        "February",
        "March",
        "April",
        "May",
        "June",
        "July",
        "August",
        "September",
        "October",
        "November",
        "December",
    ],
    date: |w, d, m, y| format!("{w} {d} {m} {y}"),
    confirmation_subject: |r| format!("Your booking at {r} is confirmed"),
    confirmation_lead: "Your table is booked. See you soon!",
    request_subject: |r| format!("Your booking request at {r}"),
    request_lead: "Thank you! The restaurant still has to accept your request. You will get an email as soon as it replies.",
    please_confirm_subject: |r| format!("Please confirm your booking at {r}"),
    please_confirm_lead: |until| {
        format!(
            "An AI assistant made this booking in your name. Please confirm it before {until}, or it will be cancelled and the table freed."
        )
    },
    please_confirm_ignore: "Didn't ask for this? Ignore this email: the booking will lapse on its own.",
    accepted_lead: "Good news: the restaurant accepted your request. See you soon!",
    declined_subject: |r| format!("Your request at {r} could not be accepted"),
    declined_lead: "We are sorry: the restaurant cannot welcome you at that time.",
    cancelled_subject: |r| format!("Your booking at {r} is cancelled"),
    cancelled_by_guest_lead: "Your booking is cancelled.",
    cancelled_by_restaurant_lead: "We are sorry: the restaurant had to cancel your booking. For any question, please contact it directly.",
    changed_subject: |r| format!("Your booking at {r} has changed"),
    changed_by_guest_lead: "Your change is saved. Here is your booking:",
    changed_by_restaurant_lead: "The restaurant changed your booking. Here are the new details:",
    awaiting_answer: "Waiting for the restaurant's answer",
    expired_subject: |r| format!("Your booking at {r} was not confirmed"),
    expired_lead: "The booking made in your name was not confirmed in time: it is cancelled and the table freed.",
    reminder_subject: |r| format!("Reminder: your booking at {r}"),
    reminder_lead: "We look forward to welcoming you. Can't make it after all? Change or cancel your booking below.",
    book_again: "Book another date",
    manage: "Change or cancel",
    confirm: "Confirm my booking",
    cancellation_policy: "Cancellation policy",
    reply: "Reply to this email to write to the restaurant.",
};

static DE: Words = Words {
    hello: |name| format!("Hallo {name},"),
    people: |n| {
        if n == 1 {
            "1 Person".into()
        } else {
            format!("{n} Personen")
        }
    },
    at: |time| format!("um {time} Uhr"),
    weekdays: [
        "Montag",
        "Dienstag",
        "Mittwoch",
        "Donnerstag",
        "Freitag",
        "Samstag",
        "Sonntag",
    ],
    months: [
        "Januar",
        "Februar",
        "März",
        "April",
        "Mai",
        "Juni",
        "Juli",
        "August",
        "September",
        "Oktober",
        "November",
        "Dezember",
    ],
    date: |w, d, m, y| format!("{w}, {d}. {m} {y}"),
    confirmation_subject: |r| format!("Ihre Reservierung bei {r} ist bestätigt"),
    confirmation_lead: "Ihr Tisch ist reserviert. Bis bald!",
    request_subject: |r| format!("Ihre Reservierungsanfrage bei {r}"),
    request_lead: "Danke! Das Restaurant muss Ihre Anfrage noch annehmen. Sie erhalten eine E-Mail, sobald es geantwortet hat.",
    please_confirm_subject: |r| format!("Bitte bestätigen Sie Ihre Reservierung bei {r}"),
    please_confirm_lead: |until| {
        format!(
            "Ein KI-Assistent hat diese Reservierung in Ihrem Namen vorgenommen. Bitte bestätigen Sie sie vor {until} Uhr, sonst wird sie storniert und der Tisch freigegeben."
        )
    },
    please_confirm_ignore: "Nichts angefragt? Ignorieren Sie diese E-Mail: Die Reservierung verfällt von selbst.",
    accepted_lead: "Gute Nachricht: Das Restaurant hat Ihre Anfrage angenommen. Bis bald!",
    declined_subject: |r| format!("Ihre Anfrage bei {r} konnte nicht angenommen werden"),
    declined_lead: "Es tut uns leid: Das Restaurant kann Sie zu diesem Zeitpunkt nicht empfangen.",
    cancelled_subject: |r| format!("Ihre Reservierung bei {r} ist storniert"),
    cancelled_by_guest_lead: "Ihre Reservierung ist storniert.",
    cancelled_by_restaurant_lead: "Es tut uns leid: Das Restaurant musste Ihre Reservierung stornieren. Bei Fragen wenden Sie sich bitte direkt an das Restaurant.",
    changed_subject: |r| format!("Ihre Reservierung bei {r} wurde geändert"),
    changed_by_guest_lead: "Ihre Änderung ist gespeichert. Hier ist Ihre Reservierung:",
    changed_by_restaurant_lead: "Das Restaurant hat Ihre Reservierung geändert. Hier sind die neuen Angaben:",
    awaiting_answer: "Wartet auf die Antwort des Restaurants",
    expired_subject: |r| format!("Ihre Reservierung bei {r} wurde nicht bestätigt"),
    expired_lead: "Die Reservierung in Ihrem Namen wurde nicht rechtzeitig bestätigt: Sie ist storniert und der Tisch freigegeben.",
    reminder_subject: |r| format!("Erinnerung: Ihre Reservierung bei {r}"),
    reminder_lead: "Wir freuen uns auf Ihren Besuch. Doch verhindert? Ändern oder stornieren Sie Ihre Reservierung unten.",
    book_again: "Ein anderes Datum reservieren",
    manage: "Ändern oder stornieren",
    confirm: "Meine Reservierung bestätigen",
    cancellation_policy: "Stornobedingungen",
    reply: "Antworten Sie auf diese E-Mail, um dem Restaurant zu schreiben.",
};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates_read_naturally_in_each_language() {
        let tz = TimeZone::get("Europe/Brussels").unwrap();
        let at: Timestamp = "2026-12-19T19:00:00Z".parse().unwrap();
        assert_eq!(Words::of("fr").date(at, &tz), "samedi 19 décembre 2026");
        assert_eq!(Words::of("nl").date(at, &tz), "zaterdag 19 december 2026");
        assert_eq!(Words::of("en").date(at, &tz), "Saturday 19 December 2026");
        assert_eq!(Words::of("de").date(at, &tz), "Samstag, 19. Dezember 2026");
        assert_eq!(Words::of("fr").time(at, &tz), "20:00");
        assert_eq!(Words::of("xx").date(at, &tz), "samedi 19 décembre 2026");
    }
}
