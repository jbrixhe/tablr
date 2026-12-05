/** The Staff API (`/api/restaurants/{restaurant}/…`), on the same origin. */

export type Translated = Record<string, string>;

export type Role = "manager" | "staff";

export type MyRestaurant = { id: string; name: string; role: Role };

export type Me = {
  person: string;
  name: string;
  language: string;
  agency: boolean;
  /** Whether a Sensitive Action needs no fresh confirmation now. */
  recently_confirmed: boolean;
  restaurants: MyRestaurant[];
};

export type Status =
  "unverified" | "pending" | "confirmed" | "cancelled" | "declined" | "expired";

export type StaffBooking = {
  id: string;
  status: Status;
  outcome: "arrived" | "no_show" | null;
  date: string;
  seating_starts: string;
  arrival: string;
  party_size: number;
  area: string | null;
  tables: string[];
  name: string | null;
  phone: string | null;
  email: string | null;
  note: string | null;
  channel: "online" | "ai_assistant" | "staff";
  language: string;
  expires_at: string | null;
  /** None for a walk-in without details. */
  guest: GuestBrief | null;
};

/** What Staff want to know about a Guest at a glance. */
export type GuestBrief = {
  id: string;
  /** The name in the Guest's record, which may differ from the one given. */
  name: string;
  note: string | null;
  /** Earlier Bookings marked Arrived. */
  visits: number;
  no_shows: number;
};

export type Day = {
  restaurant: string;
  date: string;
  areas: { id: string; name: Translated }[];
  tables: {
    id: string;
    area: string;
    name: string;
    min: number;
    max: number;
  }[];
  seatings: {
    name: Translated;
    starts: string;
    last_arrival: string;
    ends: string;
  }[];
  bookings: StaffBooking[];
};

/** Who uses the app: a logged-in person, or this Paired Device. */
export type Session =
  { kind: "person"; me: Me } | { kind: "device"; restaurant: string };

/** An answer the API refused, with its error code (e.g. `full`). */
export class ApiError extends Error {
  constructor(
    readonly status: number,
    readonly code: string,
    message: string,
  ) {
    super(message);
  }
}

async function call<T>(
  method: string,
  path: string,
  body?: unknown,
): Promise<T> {
  const response = await fetch(path, {
    method,
    credentials: "same-origin",
    headers: body === undefined ? {} : { "content-type": "application/json" },
    body: body === undefined ? undefined : JSON.stringify(body),
  });
  if (!response.ok) {
    const e = await response.json().catch(() => ({}));
    throw new ApiError(
      response.status,
      e.error ?? "internal",
      e.message ?? response.statusText,
    );
  }
  return response.status === 204 ? (undefined as T) : response.json();
}

/** Where this device remembers the Restaurant it is paired with. */
const DEVICE_KEY = "tablr.device";

/** The logged-in person, else this Paired Device, else nobody. */
export async function session(): Promise<Session | null> {
  try {
    return { kind: "person", me: await call<Me>("GET", "/api/me") };
  } catch (e) {
    if (!(e instanceof ApiError) || e.status !== 401) throw e;
  }
  const restaurant = localStorage.getItem(DEVICE_KEY);
  if (!restaurant) return null;
  try {
    await call("GET", `/api/restaurants/${restaurant}/acting`);
    return { kind: "device", restaurant };
  } catch (e) {
    if (e instanceof ApiError && (e.status === 401 || e.status === 404)) {
      localStorage.removeItem(DEVICE_KEY);
      return null;
    }
    throw e;
  }
}

/** Pairs this device with the code a Manager got. */
export async function pair(code: string): Promise<Session> {
  const paired = await call<{ restaurant: string; name: string }>(
    "POST",
    "/auth/pair",
    { code },
  );
  localStorage.setItem(DEVICE_KEY, paired.restaurant);
  return { kind: "device", restaurant: paired.restaurant };
}

export function logOut(): Promise<void> {
  return call("POST", "/auth/logout");
}

export function day(restaurant: string, date: string): Promise<Day> {
  return call("GET", `/api/restaurants/${restaurant}/day?date=${date}`);
}

export type NewStaffBooking = {
  date: string;
  arrival: string;
  party_size: number;
  name?: string;
  phone?: string;
  email?: string;
  note?: string;
};

export type BookingChange = {
  date?: string;
  arrival?: string;
  party_size?: number;
};

const bookings = (restaurant: string) =>
  `/api/restaurants/${restaurant}/bookings`;

/** Books by phone, or records a walk-in (no details). */
export function createBooking(
  restaurant: string,
  b: NewStaffBooking,
): Promise<StaffBooking> {
  return call("POST", bookings(restaurant), b);
}

export function changeBooking(
  restaurant: string,
  id: string,
  change: BookingChange,
): Promise<StaffBooking> {
  return call("PATCH", `${bookings(restaurant)}/${id}`, change);
}

export function moveTables(
  restaurant: string,
  id: string,
  tables: string[],
): Promise<StaffBooking> {
  return call("PUT", `${bookings(restaurant)}/${id}/tables`, { tables });
}

/** Accepts a Pending Booking; `tables` only for one that has none yet. */
export function confirmBooking(
  restaurant: string,
  id: string,
  tables?: string[],
): Promise<StaffBooking> {
  return call(
    "POST",
    `${bookings(restaurant)}/${id}/confirm`,
    tables ? { tables } : {},
  );
}

export function declineBooking(
  restaurant: string,
  id: string,
): Promise<StaffBooking> {
  return call("POST", `${bookings(restaurant)}/${id}/decline`);
}

export function cancelBooking(
  restaurant: string,
  id: string,
): Promise<StaffBooking> {
  return call("POST", `${bookings(restaurant)}/${id}/cancel`);
}

export function setOutcome(
  restaurant: string,
  id: string,
  outcome: "arrived" | "no_show" | null,
): Promise<StaffBooking> {
  return call("PUT", `${bookings(restaurant)}/${id}/outcome`, { outcome });
}

/** Cancels every active Booking of the Seating starting at `starts`. */
export function cancelSeating(
  restaurant: string,
  date: string,
  starts: string,
): Promise<{ cancelled: number }> {
  return call("POST", `/api/restaurants/${restaurant}/seatings/cancel`, {
    date,
    starts,
  });
}

/** A Schedule Exception still to come: closed, or other Seatings. */
export type Closure = {
  id: string;
  first: string;
  last: string;
  /** The Seatings still offered on those days; empty when closed. */
  seatings: { name: Record<string, string>; starts: string }[];
  note: string | null;
};

export function closures(restaurant: string): Promise<Closure[]> {
  return call("GET", `/api/restaurants/${restaurant}/closures`);
}

export function addClosure(
  restaurant: string,
  first: string,
  last: string,
  note: string | null,
): Promise<{ id: string }> {
  return call("POST", `/api/restaurants/${restaurant}/closures`, {
    first,
    last,
    note,
  });
}

export function reopen(restaurant: string, id: string): Promise<void> {
  return call("DELETE", `/api/restaurants/${restaurant}/closures/${id}`);
}

export function closeSeating(
  restaurant: string,
  date: string,
  starts: string,
  note: string | null,
): Promise<{ id: string }> {
  return call("POST", `/api/restaurants/${restaurant}/seatings/close`, {
    date,
    starts,
    note,
  });
}

/** How Guests may book online. */
export type BookingRules = {
  booking_window_days: number;
  minimum_notice_minutes: number;
  /** Party Size from which a Booking waits for Staff; null is off. */
  approval_threshold: number | null;
  /** Minutes before the Seating after which Guests cannot change; null is off. */
  change_cutoff_minutes: number | null;
  arrival_interval_minutes: number;
  largest_online_party: number;
};

export function rules(restaurant: string): Promise<BookingRules> {
  return call("GET", `/api/restaurants/${restaurant}/rules`);
}

export function changeRules(
  restaurant: string,
  r: BookingRules,
): Promise<BookingRules> {
  return call("PUT", `/api/restaurants/${restaurant}/rules`, r);
}

export type SeatingPlan = {
  name: Translated;
  starts: string;
  last_arrival: string;
  ends: string;
};

export type Schedule = {
  /** Seating names are given in these; the first is required. */
  languages: string[];
  /** Monday (1) to Sunday (7). */
  days: { weekday: number; seatings: SeatingPlan[] }[];
};

export function schedule(restaurant: string): Promise<Schedule> {
  return call("GET", `/api/restaurants/${restaurant}/schedule`);
}

export function changeDay(
  restaurant: string,
  weekday: number,
  seatings: {
    name: Translated;
    starts: string;
    last_arrival: string | null;
    ends: string;
  }[],
): Promise<Schedule> {
  return call(
    "PUT",
    `/api/restaurants/${restaurant}/schedule/${weekday}`,
    seatings,
  );
}

export type Sizes = { min: number; max: number };

export type Layout = {
  /** Area names are given in these; the first is required. */
  languages: string[];
  areas: { id: string; name: Translated }[];
  tables: { id: string; area: string; name: string; party_sizes: Sizes }[];
  combinations: {
    id: string;
    area: string;
    name: string;
    party_sizes: Sizes;
    tables: string[];
  }[];
};

const setup = (restaurant: string) => `/api/restaurants/${restaurant}`;

export function layout(restaurant: string): Promise<Layout> {
  return call("GET", `${setup(restaurant)}/layout`);
}

export function addArea(
  restaurant: string,
  name: Translated,
): Promise<unknown> {
  return call("POST", `${setup(restaurant)}/areas`, { name });
}

export function addTable(
  restaurant: string,
  area: string,
  name: string,
  sizes: Sizes,
): Promise<unknown> {
  return call("POST", `${setup(restaurant)}/tables`, { area, name, ...sizes });
}

export function resizeTable(
  restaurant: string,
  table: string,
  sizes: Sizes,
): Promise<void> {
  return call("PATCH", `${setup(restaurant)}/tables/${table}`, sizes);
}

export function removeTable(restaurant: string, table: string): Promise<void> {
  return call("DELETE", `${setup(restaurant)}/tables/${table}`);
}

export function addCombination(
  restaurant: string,
  name: string,
  tables: string[],
  sizes: Sizes,
): Promise<unknown> {
  return call("POST", `${setup(restaurant)}/combinations`, {
    name,
    tables,
    ...sizes,
  });
}

export function removeCombination(
  restaurant: string,
  id: string,
): Promise<void> {
  return call("DELETE", `${setup(restaurant)}/combinations/${id}`);
}

export type Profile = {
  cuisines: string[];
  features: string[];
  /** 1 (€) to 4 (€€€€). */
  price_range: number | null;
  speciality: Translated;
  description: Translated;
  address: {
    street: string;
    postcode: string;
    city: string;
    country: string;
  } | null;
  location: { latitude: number; longitude: number } | null;
  phone: string | null;
  email: string | null;
  website: string | null;
  listed: boolean;
  booking_note: Translated;
  confirmation_note: Translated;
  cancellation_policy: Translated;
};

export type ProfileView = {
  profile: Profile;
  languages: string[];
  cuisines: { key: string; label: string }[];
  features: { key: string; label: string }[];
};

export function profile(
  restaurant: string,
  lang: string,
): Promise<ProfileView> {
  return call("GET", `${setup(restaurant)}/profile?lang=${lang}`);
}

export function changeProfile(
  restaurant: string,
  lang: string,
  p: Profile,
): Promise<ProfileView> {
  return call("PUT", `${setup(restaurant)}/profile?lang=${lang}`, p);
}

export type Member = {
  person: string;
  name: string;
  email: string;
  role: Role;
  invited_at: string;
  /** Null until their first login. */
  joined_at: string | null;
};

export function members(restaurant: string): Promise<Member[]> {
  return call("GET", `${setup(restaurant)}/members`);
}

export function invite(
  restaurant: string,
  who: { name: string; email: string; language: string; role: Role },
): Promise<{
  person: string;
  account: "created" | "existing" | "not_created";
}> {
  return call("POST", `${setup(restaurant)}/members`, who);
}

export function changeRole(
  restaurant: string,
  person: string,
  role: Role,
): Promise<void> {
  return call("PATCH", `${setup(restaurant)}/members/${person}`, { role });
}

export function removeMember(
  restaurant: string,
  person: string,
): Promise<void> {
  return call("DELETE", `${setup(restaurant)}/members/${person}`);
}

export type Device = {
  id: string;
  name: string;
  paired_at: string;
  last_seen_at: string;
  revoked_at: string | null;
};

export function devices(restaurant: string): Promise<Device[]> {
  return call("GET", `${setup(restaurant)}/devices`);
}

export function startPairing(
  restaurant: string,
  name: string,
): Promise<{ code: string; expires_at: string }> {
  return call("POST", `${setup(restaurant)}/devices/pairings`, { name });
}

export function revokeDevice(restaurant: string, id: string): Promise<void> {
  return call("DELETE", `${setup(restaurant)}/devices/${id}`);
}

export type Emails = {
  /** Null: the address in the Restaurant Profile. */
  email: string | null;
  new_bookings: boolean;
  changes: boolean;
  cancellations: boolean;
  morning_summary: boolean;
};

export function emails(restaurant: string): Promise<Emails> {
  return call("GET", `${setup(restaurant)}/emails`);
}

export function changeEmails(restaurant: string, e: Emails): Promise<Emails> {
  return call("PUT", `${setup(restaurant)}/emails`, e);
}

export type AuditEntry = {
  id: string;
  at: string;
  by:
    | { kind: "member"; person: string; name: string | null }
    | { kind: "agency"; person: string }
    | { kind: "paired_device"; device: string }
    | { kind: "tablr" };
  action: string;
  details: unknown;
};

export function auditLog(
  restaurant: string,
  before?: string,
): Promise<AuditEntry[]> {
  const q = before ? `?limit=50&before=${before}` : "?limit=50";
  return call("GET", `${setup(restaurant)}/audit-log${q}`);
}

/** Sends a person to confirm who they are, then back here. */
export function confirmIdentity(lang: string): void {
  const back = location.pathname + location.search;
  location.assign(
    `/auth/confirm?return_to=${encodeURIComponent(back)}&lang=${lang}`,
  );
}

export type Guest = {
  id: string;
  name: string;
  email: string | null;
  phone: string | null;
  note: string | null;
  visits: number;
  no_shows: number;
  cancellations: number;
  last_visit: string | null;
};

export type GuestRecord = {
  guest: Guest;
  language: string | null;
  /** Newest first. */
  history: {
    id: string;
    date: string;
    arrival: string;
    party_size: number;
    status: Status;
    outcome: "arrived" | "no_show" | null;
    channel: StaffBooking["channel"];
  }[];
};

export type GuestChange = {
  name: string;
  email: string | null;
  phone: string | null;
  note: string | null;
};

const guests = (restaurant: string) => `/api/restaurants/${restaurant}/guests`;

/** Guests whose name, email or phone contains `q`; the latest when empty. */
export function searchGuests(restaurant: string, q: string): Promise<Guest[]> {
  return call("GET", `${guests(restaurant)}?q=${encodeURIComponent(q)}`);
}

export function guestRecord(
  restaurant: string,
  id: string,
): Promise<GuestRecord> {
  return call("GET", `${guests(restaurant)}/${id}`);
}

export function changeGuest(
  restaurant: string,
  id: string,
  change: GuestChange,
): Promise<GuestRecord> {
  return call("PATCH", `${guests(restaurant)}/${id}`, change);
}

/** Deletes a Guest at their request: a Manager's Sensitive Action. */
export function eraseGuest(restaurant: string, id: string): Promise<void> {
  return call("DELETE", `${guests(restaurant)}/${id}`);
}
