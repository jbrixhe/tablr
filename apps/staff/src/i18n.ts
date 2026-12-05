import type { Status } from "./api";

/** The Staff app's words, in French and English for now. */
export type Language = "fr" | "en";

export function chooseLanguage(preferred: string | undefined): Language {
  return preferred?.toLowerCase().startsWith("en") ? "en" : "fr";
}

const fr = {
  loading: "Chargement…",
  error: "Tablr ne répond pas. Réessayez dans un instant.",
  retry: "Réessayer",
  welcome: "Tablr",
  logIn: "Se connecter",
  logInHint: "Gérant·e ou équipe : connectez-vous avec votre adresse email.",
  pairTitle: "Tablette du restaurant",
  pairHint: "Entrez le code que le ou la gérant·e a créé dans Tablr.",
  pairCode: "Code",
  pair: "Associer",
  pairRefused: "Ce code n'est pas valable, ou a expiré.",
  logOut: "Se déconnecter",
  noRestaurant: "Vous ne faites partie d'aucun restaurant.",
  restaurant: "Restaurant",
  today: "Aujourd'hui",
  previousDay: "Jour précédent",
  nextDay: "Jour suivant",
  closed: "Fermé ce jour-là.",
  noBookings: "Aucune réservation.",
  covers: (n: number) => `${n} couvert${n > 1 ? "s" : ""}`,
  bookings: (n: number) => `${n} réservation${n > 1 ? "s" : ""}`,
  people: (n: number) => `${n} pers.`,
  walkIn: "Sans nom",
  noTable: "Sans table",
  ended: (n: number) => `Annulées ou refusées (${n})`,
  otherTimes: "Hors service",
  status: {
    unverified: "Pas encore confirmée par le client",
    pending: "À accepter",
    confirmed: "Confirmée",
    cancelled: "Annulée",
    declined: "Refusée",
    expired: "Expirée",
  } satisfies Record<Status, string>,
  arrived: "Arrivé",
  noShow: "Absent",
  guests: "Clients",
  guestsTitle: "Clients",
  searchGuests: "Nom, email ou téléphone",
  noGuests: "Aucun client trouvé.",
  guestRecord: "Fiche client",
  visits: (n: number) => `${n} visite${n > 1 ? "s" : ""}`,
  noShows: (n: number) => `${n} absence${n > 1 ? "s" : ""}`,
  cancellations: (n: number) => `${n} annulation${n > 1 ? "s" : ""}`,
  firstVisit: "Première visite",
  lastVisit: (d: string) => `Dernière visite : ${d}`,
  guestNote: "Note sur le client",
  knownAs: (name: string) => `Fiche : ${name}`,
  history: "Réservations",
  editGuest: "Modifier la fiche",
  toAccept: (n: number) => `${n} à accepter`,
  newMark: "Nouveau",
  freeTables: (n: number) =>
    `${n} table${n > 1 ? "s" : ""} libre${n > 1 ? "s" : ""}`,
  cancelSeating: "Annuler le service",
  cancelSeatingConfirm: (seating: string, n: number) =>
    `Annuler ${n > 1 ? `les ${n} réservations` : "la réservation"} de ${seating} ?`,
  cancelSeatingGuests:
    "Les clients en sont informés par email. Le service reste ouvert aux réservations tant que vous ne le fermez pas.",
  closeSeating: "Fermer le service",
  closeSeatingConfirm: (seating: string, date: string) =>
    `Fermer ${seating} le ${date} ?`,
  closeSeatingHint:
    "Plus personne ne pourra réserver à ce service ce jour-là. Les autres services restent ouverts.",
  closeToo: "Fermer aussi le service ?",
  closures: "Fermetures",
  closuresTitle: "Fermetures à venir",
  noClosures: "Aucune fermeture prévue.",
  closedDays: (first: string, last: string) =>
    first === last ? first : `Du ${first} au ${last}`,
  closedAllDay: "Fermé",
  onlySeatings: (names: string) => `Seulement : ${names}`,
  reopen: "Rouvrir",
  addClosure: "Ajouter une fermeture",
  firstDay: "Premier jour",
  lastDay: "Dernier jour",
  closureNote: "Motif",
  bookingsInTheWay:
    "Des réservations restent sur ces jours : annulez-les d'abord.",
  close: "Fermer",
  newBooking: "Réservation",
  walkInButton: "Client sans réservation",
  newBookingTitle: "Nouvelle réservation",
  walkInTitle: "Client sans réservation",
  date: "Date",
  arrival: "Heure d'arrivée",
  partySize: "Personnes",
  name: "Nom",
  phone: "Téléphone",
  email: "Email",
  note: "Remarque",
  optional: "facultatif",
  book: "Réserver",
  seat: "Installer",
  accept: "Accepter",
  decline: "Refuser",
  markArrived: "Arrivé",
  markNoShow: "Absent",
  clearOutcome: "Annuler le pointage",
  moveTables: "Changer de table",
  change: "Modifier",
  cancelBooking: "Annuler la réservation",
  cancelConfirm: "Annuler cette réservation ?",
  guestIsTold: "Le client en est informé par email.",
  keep: "Garder",
  save: "Enregistrer",
  chooseTables: "Choisir les tables",
  seats: (min: number, max: number) =>
    min === max ? `${max} pl.` : `${min}–${max} pl.`,
  taken: "occupée",
  moveHere: "Installer ici",
  acceptHere: "Accepter à ces tables",
  tooSmall: (n: number) => `Ces tables ne suffisent pas pour ${n} personnes.`,
  back: "Retour",
  refused: {
    full: "Plus de table libre à cette heure.",
    already_booked: "Ce client a déjà une réservation à ce service.",
    no_such_arrival: "Aucun service n'accueille d'arrivée à cette heure.",
    not_now: "Ce n'est plus possible pour cette réservation.",
    too_late: "Il est trop tard pour la modifier.",
    affects_bookings: "Des réservations restent : annulez-les d'abord.",
  } as Record<string, string>,
  channel: {
    online: "En ligne",
    ai_assistant: "Assistant IA",
    staff: "Par l'équipe",
  },
};

export type Words = typeof fr;

const en: Words = {
  loading: "Loading…",
  error: "Tablr is not answering. Try again in a moment.",
  retry: "Try again",
  welcome: "Tablr",
  logIn: "Log in",
  logInHint: "Managers and Staff: log in with your email address.",
  pairTitle: "Restaurant tablet",
  pairHint: "Enter the code a Manager created in Tablr.",
  pairCode: "Code",
  pair: "Pair",
  pairRefused: "This code is not valid, or has expired.",
  logOut: "Log out",
  noRestaurant: "You are not a member of any Restaurant.",
  restaurant: "Restaurant",
  today: "Today",
  previousDay: "Previous day",
  nextDay: "Next day",
  closed: "Closed that day.",
  noBookings: "No bookings.",
  covers: (n) => `${n} ${n === 1 ? "person" : "people"}`,
  bookings: (n) => `${n} booking${n === 1 ? "" : "s"}`,
  people: (n) => `${n} ppl`,
  walkIn: "No name",
  noTable: "No table",
  ended: (n) => `Cancelled or declined (${n})`,
  otherTimes: "Outside the Seatings",
  status: {
    unverified: "Not yet confirmed by the Guest",
    pending: "To accept",
    confirmed: "Confirmed",
    cancelled: "Cancelled",
    declined: "Declined",
    expired: "Expired",
  },
  arrived: "Arrived",
  noShow: "No-show",
  guests: "Guests",
  guestsTitle: "Guests",
  searchGuests: "Name, email or phone",
  noGuests: "No Guest found.",
  guestRecord: "Guest record",
  visits: (n) => `${n} visit${n === 1 ? "" : "s"}`,
  noShows: (n) => `${n} no-show${n === 1 ? "" : "s"}`,
  cancellations: (n) => `${n} cancellation${n === 1 ? "" : "s"}`,
  firstVisit: "First visit",
  lastVisit: (d) => `Last visit: ${d}`,
  guestNote: "Note about the Guest",
  knownAs: (name) => `Record: ${name}`,
  history: "Bookings",
  editGuest: "Edit record",
  toAccept: (n) => `${n} to accept`,
  newMark: "New",
  freeTables: (n) => `${n} free table${n === 1 ? "" : "s"}`,
  cancelSeating: "Cancel the Seating",
  cancelSeatingConfirm: (seating, n) =>
    `Cancel ${n === 1 ? "the booking" : `all ${n} bookings`} of ${seating}?`,
  cancelSeatingGuests:
    "Their Guests are told by email. The Seating stays open for booking until you close it.",
  closeSeating: "Close the Seating",
  closeSeatingConfirm: (seating, date) => `Close ${seating} on ${date}?`,
  closeSeatingHint:
    "No one can book that Seating on that day any more. The day's other Seatings stay open.",
  closeToo: "Close the Seating too?",
  closures: "Closures",
  closuresTitle: "Closures to come",
  noClosures: "No closures planned.",
  closedDays: (first, last) => (first === last ? first : `${first} to ${last}`),
  closedAllDay: "Closed",
  onlySeatings: (names) => `Only: ${names}`,
  reopen: "Reopen",
  addClosure: "Add a closure",
  firstDay: "First day",
  lastDay: "Last day",
  closureNote: "Reason",
  bookingsInTheWay: "Bookings remain on those days: cancel them first.",
  close: "Close",
  newBooking: "Booking",
  walkInButton: "Walk-in",
  newBookingTitle: "New booking",
  walkInTitle: "Walk-in",
  date: "Date",
  arrival: "Arrival",
  partySize: "People",
  name: "Name",
  phone: "Phone",
  email: "Email",
  note: "Note",
  optional: "optional",
  book: "Book",
  seat: "Seat",
  accept: "Accept",
  decline: "Decline",
  markArrived: "Arrived",
  markNoShow: "No-show",
  clearOutcome: "Undo",
  moveTables: "Move tables",
  change: "Change",
  cancelBooking: "Cancel booking",
  cancelConfirm: "Cancel this booking?",
  guestIsTold: "The Guest is told by email.",
  keep: "Keep it",
  save: "Save",
  chooseTables: "Choose tables",
  seats: (min, max) => (min === max ? `${max} seats` : `${min}–${max} seats`),
  taken: "taken",
  moveHere: "Seat here",
  acceptHere: "Accept at these tables",
  tooSmall: (n) => `These tables do not seat ${n}.`,
  back: "Back",
  refused: {
    full: "No free table at that time.",
    already_booked: "This Guest already has a booking in that Seating.",
    no_such_arrival: "No Seating takes arrivals at that time.",
    not_now: "Not possible for this booking any more.",
    too_late: "Too late to change it.",
    affects_bookings: "Bookings remain: cancel them first.",
  },
  channel: {
    online: "Online",
    ai_assistant: "AI Assistant",
    staff: "By Staff",
  },
};

export const words: Record<Language, Words> = { fr, en };

/** A translated text in `lang`, else in any language it has. */
export function pick(t: Record<string, string>, lang: Language): string {
  return t[lang] ?? Object.values(t)[0] ?? "";
}

/** `2027-01-15` as "vendredi 15 janvier". */
export function formatDate(date: string, lang: Language): string {
  const [y, m, d] = date.split("-").map(Number);
  return new Date(Date.UTC(y, m - 1, d)).toLocaleDateString(
    lang === "fr" ? "fr-BE" : "en-GB",
    {
      weekday: "long",
      day: "numeric",
      month: "long",
      timeZone: "UTC",
    },
  );
}

/** The date `days` after `date`, both as `2027-01-15`. */
export function addDays(date: string, days: number): string {
  const [y, m, d] = date.split("-").map(Number);
  return new Date(Date.UTC(y, m - 1, d + days)).toISOString().slice(0, 10);
}

/** Today on this device, as `2027-01-15`. */
export function today(): string {
  const now = new Date();
  return addDays(
    `${now.getFullYear()}-${String(now.getMonth() + 1).padStart(2, "0")}-${String(now.getDate()).padStart(2, "0")}`,
    0,
  );
}

/** The time now on this device, as `19:07`. */
export function nowTime(): string {
  const d = new Date();
  return `${String(d.getHours()).padStart(2, "0")}:${String(d.getMinutes()).padStart(2, "0")}`;
}
