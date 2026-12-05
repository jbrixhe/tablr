/** The widget's words in each language a Restaurant may offer. */

import type { Translated } from "./api";

export const LANGUAGES = ["fr", "nl", "en", "de"] as const;
export type Language = (typeof LANGUAGES)[number];

type Messages = {
  partySize: string;
  people: (n: number) => string;
  more: string;
  largerGroups: (largest: number, phone: string | null) => string;
  area: string;
  noPreference: string;
  date: string;
  previousMonth: string;
  nextMonth: string;
  time: string;
  pickDate: string;
  loading: string;
  closed: string;
  full: string;
  onRequest: string;
  details: string;
  name: string;
  email: string;
  phone: string;
  note: string;
  notePlaceholder: string;
  book: string;
  request: string;
  booking: string;
  cancellationPolicy: string;
  summary: (date: string, time: string, people: string) => string;
  confirmed: string;
  pending: string;
  unverified: string;
  verify: string;
  verified: string;
  manageLink: string;
  keepLink: string;
  bookAgain: string;
  yourBooking: string;
  status: Record<string, string>;
  change: string;
  saveChange: string;
  keep: string;
  cancel: string;
  reallyCancel: string;
  yesCancel: string;
  cancelled: string;
  changed: string;
  errors: Record<string, string>;
};

const fr: Messages = {
  partySize: "Nombre de personnes",
  people: (n) => (n === 1 ? "1 personne" : `${n} personnes`),
  more: "Plus",
  largerGroups: (largest, phone) =>
    `Plus de ${largest} personnes ? Appelez le restaurant${phone ? ` au ${phone}` : ""}.`,
  area: "Où souhaitez-vous être installés ?",
  noPreference: "Pas de préférence",
  date: "Date",
  previousMonth: "Mois précédent",
  nextMonth: "Mois suivant",
  time: "Heure d'arrivée",
  pickDate: "Choisissez une date pour voir les heures libres.",
  loading: "Un instant…",
  closed: "Le restaurant est fermé ce jour-là.",
  full: "Complet",
  onRequest: "Sur demande : le restaurant confirmera votre réservation.",
  details: "Vos coordonnées",
  name: "Nom",
  email: "E-mail",
  phone: "Téléphone",
  note: "Un mot pour le restaurant (facultatif)",
  notePlaceholder: "Allergies, chaise haute, occasion spéciale…",
  book: "Réserver",
  request: "Envoyer la demande",
  booking: "Réservation en cours…",
  cancellationPolicy: "Conditions d'annulation",
  summary: (date, time, people) => `${date} à ${time}, ${people}`,
  confirmed: "C'est réservé ! À bientôt.",
  pending: "Demande envoyée. Le restaurant vous répondra rapidement.",
  unverified: "Confirmez votre réservation avec le lien reçu par e-mail.",
  verify: "Confirmer ma réservation",
  verified: "Merci !",
  manageLink: "Modifier ou annuler ma réservation",
  keepLink:
    "Gardez ce lien : il permet de modifier ou d'annuler votre réservation.",
  bookAgain: "Nouvelle réservation",
  yourBooking: "Votre réservation",
  status: {
    unverified: "À confirmer par e-mail",
    pending: "En attente de confirmation du restaurant",
    confirmed: "Confirmée",
    cancelled: "Annulée",
    declined: "Refusée par le restaurant",
    expired: "Expirée",
  },
  change: "Modifier",
  saveChange: "Enregistrer",
  keep: "Retour",
  cancel: "Annuler la réservation",
  reallyCancel: "Voulez-vous vraiment annuler ?",
  yesCancel: "Oui, annuler",
  cancelled: "Votre réservation est annulée.",
  changed: "Votre réservation est modifiée.",
  errors: {
    full: "Cette heure vient d'être prise. Choisissez-en une autre.",
    no_such_arrival:
      "Cette heure n'est plus proposée. Choisissez-en une autre.",
    already_booked: "Vous avez déjà une réservation pour ce service.",
    call_the_restaurant:
      "Pour un groupe de cette taille, appelez le restaurant.",
    too_late:
      "Il est trop tard pour modifier en ligne : appelez le restaurant.",
    needs_approval:
      "Ce changement doit être accepté par le restaurant : appelez-le pour le demander.",
    not_now: "Cette réservation ne peut plus être modifiée.",
    not_found: "Réservation introuvable. Vérifiez le lien.",
    bot_check_failed: "La vérification anti-robot a échoué. Réessayez.",
    invalid: "Vérifiez les informations saisies.",
    offline: "Pas de connexion. Réessayez dans un instant.",
    internal:
      "Un problème est survenu de notre côté. Réessayez dans un instant.",
  },
};

const nl: Messages = {
  partySize: "Aantal personen",
  people: (n) => (n === 1 ? "1 persoon" : `${n} personen`),
  more: "Meer",
  largerGroups: (largest, phone) =>
    `Meer dan ${largest} personen? Bel het restaurant${phone ? ` op ${phone}` : ""}.`,
  area: "Waar wilt u zitten?",
  noPreference: "Geen voorkeur",
  date: "Datum",
  previousMonth: "Vorige maand",
  nextMonth: "Volgende maand",
  time: "Aankomstuur",
  pickDate: "Kies een datum om de vrije uren te zien.",
  loading: "Even geduld…",
  closed: "Het restaurant is die dag gesloten.",
  full: "Volzet",
  onRequest: "Op aanvraag: het restaurant bevestigt uw reservering.",
  details: "Uw gegevens",
  name: "Naam",
  email: "E-mail",
  phone: "Telefoon",
  note: "Een woordje voor het restaurant (optioneel)",
  notePlaceholder: "Allergieën, kinderstoel, speciale gelegenheid…",
  book: "Reserveren",
  request: "Aanvraag versturen",
  booking: "Bezig met reserveren…",
  cancellationPolicy: "Annuleringsvoorwaarden",
  summary: (date, time, people) => `${date} om ${time}, ${people}`,
  confirmed: "Gereserveerd! Tot binnenkort.",
  pending: "Aanvraag verstuurd. Het restaurant antwoordt u snel.",
  unverified: "Bevestig uw reservering via de link in uw e-mail.",
  verify: "Mijn reservering bevestigen",
  verified: "Bedankt!",
  manageLink: "Mijn reservering wijzigen of annuleren",
  keepLink: "Bewaar deze link: hiermee wijzigt of annuleert u uw reservering.",
  bookAgain: "Nieuwe reservering",
  yourBooking: "Uw reservering",
  status: {
    unverified: "Te bevestigen via e-mail",
    pending: "Wacht op bevestiging van het restaurant",
    confirmed: "Bevestigd",
    cancelled: "Geannuleerd",
    declined: "Geweigerd door het restaurant",
    expired: "Verlopen",
  },
  change: "Wijzigen",
  saveChange: "Opslaan",
  keep: "Terug",
  cancel: "Reservering annuleren",
  reallyCancel: "Wilt u echt annuleren?",
  yesCancel: "Ja, annuleren",
  cancelled: "Uw reservering is geannuleerd.",
  changed: "Uw reservering is gewijzigd.",
  errors: {
    full: "Dit uur is net genomen. Kies een ander.",
    no_such_arrival: "Dit uur wordt niet meer aangeboden. Kies een ander.",
    already_booked: "U hebt al een reservering voor deze shift.",
    call_the_restaurant: "Bel het restaurant voor een groep van deze grootte.",
    too_late: "Online wijzigen kan niet meer: bel het restaurant.",
    needs_approval:
      "Deze wijziging moet het restaurant goedkeuren: bel om ze te vragen.",
    not_now: "Deze reservering kan niet meer gewijzigd worden.",
    not_found: "Reservering niet gevonden. Controleer de link.",
    bot_check_failed: "De controle tegen robots is mislukt. Probeer opnieuw.",
    invalid: "Controleer de ingevulde gegevens.",
    offline: "Geen verbinding. Probeer zo dadelijk opnieuw.",
    internal: "Er ging iets mis bij ons. Probeer zo dadelijk opnieuw.",
  },
};

const en: Messages = {
  partySize: "Number of people",
  people: (n) => (n === 1 ? "1 person" : `${n} people`),
  more: "More",
  largerGroups: (largest, phone) =>
    `More than ${largest} people? Call the restaurant${phone ? ` on ${phone}` : ""}.`,
  area: "Where would you like to sit?",
  noPreference: "No preference",
  date: "Date",
  previousMonth: "Previous month",
  nextMonth: "Next month",
  time: "Arrival time",
  pickDate: "Pick a date to see the free times.",
  loading: "One moment…",
  closed: "The restaurant is closed that day.",
  full: "Full",
  onRequest: "On request: the restaurant will confirm your booking.",
  details: "Your details",
  name: "Name",
  email: "Email",
  phone: "Phone",
  note: "A note for the restaurant (optional)",
  notePlaceholder: "Allergies, high chair, special occasion…",
  book: "Book",
  request: "Send the request",
  booking: "Booking…",
  cancellationPolicy: "Cancellation policy",
  summary: (date, time, people) => `${date} at ${time}, ${people}`,
  confirmed: "You're booked! See you soon.",
  pending: "Request sent. The restaurant will answer you soon.",
  unverified: "Confirm your booking with the link we emailed you.",
  verify: "Confirm my booking",
  verified: "Thank you!",
  manageLink: "Change or cancel my booking",
  keepLink: "Keep this link: it lets you change or cancel your booking.",
  bookAgain: "Make another booking",
  yourBooking: "Your booking",
  status: {
    unverified: "To confirm by email",
    pending: "Waiting for the restaurant to confirm",
    confirmed: "Confirmed",
    cancelled: "Cancelled",
    declined: "Declined by the restaurant",
    expired: "Expired",
  },
  change: "Change",
  saveChange: "Save",
  keep: "Back",
  cancel: "Cancel the booking",
  reallyCancel: "Do you really want to cancel?",
  yesCancel: "Yes, cancel",
  cancelled: "Your booking is cancelled.",
  changed: "Your booking is changed.",
  errors: {
    full: "That time was just taken. Please pick another.",
    no_such_arrival: "That time is no longer offered. Please pick another.",
    already_booked: "You already have a booking for this sitting.",
    call_the_restaurant: "For a group this size, please call the restaurant.",
    too_late: "It's too late to change online: please call the restaurant.",
    needs_approval:
      "The restaurant must approve this change: please call to ask.",
    not_now: "This booking can no longer be changed.",
    not_found: "Booking not found. Please check the link.",
    bot_check_failed: "The robot check failed. Please try again.",
    invalid: "Please check what you entered.",
    offline: "No connection. Please try again in a moment.",
    internal: "Something went wrong on our side. Please try again in a moment.",
  },
};

const de: Messages = {
  partySize: "Anzahl Personen",
  people: (n) => (n === 1 ? "1 Person" : `${n} Personen`),
  more: "Mehr",
  largerGroups: (largest, phone) =>
    `Mehr als ${largest} Personen? Rufen Sie das Restaurant an${phone ? ` unter ${phone}` : ""}.`,
  area: "Wo möchten Sie sitzen?",
  noPreference: "Keine Präferenz",
  date: "Datum",
  previousMonth: "Vorheriger Monat",
  nextMonth: "Nächster Monat",
  time: "Ankunftszeit",
  pickDate: "Wählen Sie ein Datum, um die freien Zeiten zu sehen.",
  loading: "Einen Moment…",
  closed: "Das Restaurant ist an diesem Tag geschlossen.",
  full: "Ausgebucht",
  onRequest: "Auf Anfrage: das Restaurant bestätigt Ihre Reservierung.",
  details: "Ihre Angaben",
  name: "Name",
  email: "E-Mail",
  phone: "Telefon",
  note: "Eine Nachricht an das Restaurant (optional)",
  notePlaceholder: "Allergien, Kinderstuhl, besonderer Anlass…",
  book: "Reservieren",
  request: "Anfrage senden",
  booking: "Wird reserviert…",
  cancellationPolicy: "Stornierungsbedingungen",
  summary: (date, time, people) => `${date} um ${time}, ${people}`,
  confirmed: "Reserviert! Bis bald.",
  pending: "Anfrage gesendet. Das Restaurant antwortet Ihnen bald.",
  unverified: "Bestätigen Sie Ihre Reservierung über den Link in Ihrer E-Mail.",
  verify: "Meine Reservierung bestätigen",
  verified: "Danke!",
  manageLink: "Meine Reservierung ändern oder stornieren",
  keepLink:
    "Bewahren Sie diesen Link auf: damit ändern oder stornieren Sie Ihre Reservierung.",
  bookAgain: "Neue Reservierung",
  yourBooking: "Ihre Reservierung",
  status: {
    unverified: "Per E-Mail zu bestätigen",
    pending: "Wartet auf Bestätigung des Restaurants",
    confirmed: "Bestätigt",
    cancelled: "Storniert",
    declined: "Vom Restaurant abgelehnt",
    expired: "Abgelaufen",
  },
  change: "Ändern",
  saveChange: "Speichern",
  keep: "Zurück",
  cancel: "Reservierung stornieren",
  reallyCancel: "Möchten Sie wirklich stornieren?",
  yesCancel: "Ja, stornieren",
  cancelled: "Ihre Reservierung ist storniert.",
  changed: "Ihre Reservierung ist geändert.",
  errors: {
    full: "Diese Zeit wurde gerade vergeben. Bitte wählen Sie eine andere.",
    no_such_arrival:
      "Diese Zeit wird nicht mehr angeboten. Bitte wählen Sie eine andere.",
    already_booked: "Sie haben für diesen Service schon eine Reservierung.",
    call_the_restaurant:
      "Für eine Gruppe dieser Größe rufen Sie bitte das Restaurant an.",
    too_late:
      "Online-Änderungen sind nicht mehr möglich: bitte rufen Sie das Restaurant an.",
    needs_approval:
      "Diese Änderung muss das Restaurant genehmigen: bitte rufen Sie an.",
    not_now: "Diese Reservierung kann nicht mehr geändert werden.",
    not_found: "Reservierung nicht gefunden. Bitte prüfen Sie den Link.",
    bot_check_failed:
      "Die Prüfung gegen Roboter ist fehlgeschlagen. Bitte erneut versuchen.",
    invalid: "Bitte prüfen Sie Ihre Angaben.",
    offline: "Keine Verbindung. Bitte gleich erneut versuchen.",
    internal:
      "Bei uns ist etwas schiefgelaufen. Bitte gleich erneut versuchen.",
  },
};

export const MESSAGES: Record<Language, Messages> = { fr, nl, en, de };

export function isLanguage(s: string | null | undefined): s is Language {
  return !!s && (LANGUAGES as readonly string[]).includes(s);
}

/**
 * The language to show: the one asked for, else the browser's, else the
 * Restaurant's first, as long as the Restaurant offers it.
 */
export function chooseLanguage(
  offered: string[],
  asked: string | null | undefined,
  browser: readonly string[],
): Language {
  const usable = offered.filter(isLanguage);
  const wanted = [asked, ...browser.map((l) => l.slice(0, 2).toLowerCase())];
  return (wanted.find((l) => l && usable.includes(l as Language)) ??
    usable[0] ??
    "fr") as Language;
}

/** A Restaurant's own text in `lang`, else in its first language. */
export function pick(
  text: Translated,
  lang: string,
  offered: string[],
): string {
  return (
    text[lang] ??
    offered.map((l) => text[l]).find(Boolean) ??
    Object.values(text)[0] ??
    ""
  );
}

export function errorMessage(messages: Messages, code: string): string {
  return messages.errors[code] ?? messages.errors.internal;
}
