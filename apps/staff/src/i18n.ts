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
  covers: (n) => `${n} cover${n === 1 ? "" : "s"}`,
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
