/** The public booking API (`/api/public/…`), as the widget uses it. */

export type Translated = Record<string, string>;

export type RestaurantInfo = {
  name: string;
  /** The first is the default. */
  languages: string[];
  time_zone: string;
  areas: { id: string; name: Translated }[];
  largest_online_party: number;
  booking_window_days: number;
  phone: string | null;
  booking_note: Translated;
  cancellation_policy: Translated;
  turnstile_site_key: string | null;
};

export type Offer = "book" | "request" | "full";

export type SeatingChoice = {
  name: Translated;
  /** Local times, e.g. "19:30". */
  arrival_times: string[];
  offer: Offer;
};

export type BookingStatus =
  "unverified" | "pending" | "confirmed" | "cancelled" | "declined" | "expired";

export type GuestBooking = {
  status: BookingStatus;
  seating: Translated;
  date: string;
  arrival: string;
  party_size: number;
  area: string | null;
  expires_at: string | null;
};

export type NewBooking = {
  date: string;
  arrival: string;
  party_size: number;
  area: string | null;
  name: string;
  email: string;
  phone: string;
  language: string;
  note: string | null;
  turnstile: string | null;
};

export type BookingChange = {
  date?: string;
  arrival?: string;
  party_size?: number;
};

/** An answer the API refused, with its error code (e.g. `full`). */
export class ApiError extends Error {
  constructor(
    readonly code: string,
    message: string,
  ) {
    super(message);
  }
}

export class Api {
  private readonly base: string;

  constructor(server: string, restaurant: string) {
    this.base = `${server.replace(/\/$/, "")}/api/public/restaurants/${encodeURIComponent(restaurant)}`;
  }

  restaurant(): Promise<RestaurantInfo> {
    return this.call("GET", "");
  }

  availability(
    date: string,
    partySize: number,
    area: string | null,
  ): Promise<SeatingChoice[]> {
    const q = new URLSearchParams({ date, party_size: String(partySize) });
    if (area) q.set("area", area);
    return this.call("GET", `/availability?${q}`);
  }

  book(
    booking: NewBooking,
  ): Promise<{ booking: GuestBooking; manage_token: string | null }> {
    return this.call("POST", "/bookings", booking);
  }

  myBooking(token: string): Promise<GuestBooking> {
    return this.call("GET", "/my-booking", undefined, token);
  }

  change(token: string, change: BookingChange): Promise<GuestBooking> {
    return this.call("PATCH", "/my-booking", change, token);
  }

  /** The Guest confirms an AI Assistant's Booking, from the emailed link. */
  verify(token: string): Promise<GuestBooking> {
    return this.call("POST", "/my-booking/verify", undefined, token);
  }

  cancel(token: string): Promise<GuestBooking> {
    return this.call("DELETE", "/my-booking", undefined, token);
  }

  private async call<T>(
    method: string,
    path: string,
    body?: unknown,
    token?: string,
  ): Promise<T> {
    const headers: Record<string, string> = {};
    if (body !== undefined) headers["content-type"] = "application/json";
    if (token) headers.authorization = `Bearer ${token}`;
    let response: Response;
    try {
      response = await fetch(this.base + path, {
        method,
        headers,
        body: body === undefined ? undefined : JSON.stringify(body),
      });
    } catch {
      throw new ApiError("offline", "network error");
    }
    const data = await response.json().catch(() => null);
    if (!response.ok) {
      throw new ApiError(
        data?.error ?? "internal",
        data?.message ?? response.statusText,
      );
    }
    return data as T;
  }
}
