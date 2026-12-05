import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type {
  BookingRules,
  AuditEntry,
  Closure,
  Day,
  Device,
  Emails,
  Member,
  Layout,
  ProfileView,
  GuestRecord,
  Me,
  Schedule,
  StaffBooking,
} from "./api";
import { App } from "./App";
import { addDays, nowTime, today } from "./i18n";

const CHEZ_MARIE = "r-marie";
const BISTRO = "r-bistro";

function booking(b: Partial<StaffBooking>): StaffBooking {
  return {
    id: crypto.randomUUID(),
    status: "confirmed",
    outcome: null,
    date: today(),
    seating_starts: "19:00",
    arrival: "19:30",
    party_size: 2,
    area: null,
    tables: ["t1"],
    name: "Jan Peeters",
    phone: null,
    email: null,
    note: null,
    channel: "online",
    language: "fr",
    expires_at: null,
    guest: null,
    ...b,
  };
}

function dayOf(restaurant: string, bookings: StaffBooking[]): Day {
  return {
    restaurant,
    date: today(),
    areas: [{ id: "a1", name: { fr: "Salle", en: "Room" } }],
    tables: [
      { id: "t1", area: "a1", name: "T1", min: 1, max: 2 },
      { id: "t2", area: "a1", name: "T2", min: 1, max: 2 },
    ],
    seatings: [
      {
        name: { fr: "Midi", en: "Lunch" },
        starts: "12:00",
        last_arrival: "13:30",
        ends: "14:30",
      },
      {
        name: { fr: "Soir", en: "Dinner" },
        starts: "19:00",
        last_arrival: "21:30",
        ends: "23:00",
      },
    ],
    bookings,
  };
}

let me: Me | null;
let days: Record<string, Day>;
let pairedWith: string | null;
let calls: string[];
let sent: { method: string; url: string; body: unknown }[];
let refuse: string | null;
let records: Record<string, GuestRecord>;
let closed: Closure[];
let rules: BookingRules;
let week: Schedule;
let lay: Layout;
let prof: ProfileView;
let team: Member[];
let tablets: Device[];
let mail: Emails;
let log: AuditEntry[];

function reply(status: number, body?: unknown) {
  return new Response(body === undefined ? null : JSON.stringify(body), {
    status,
    headers: { "content-type": "application/json" },
  });
}

beforeEach(() => {
  // A tablet in Brussels; a logged-in person's own language wins.
  Object.defineProperty(navigator, "language", {
    value: "fr-BE",
    configurable: true,
  });
  localStorage.clear();
  history.replaceState(null, "", "/");
  me = null;
  pairedWith = null;
  calls = [];
  sent = [];
  refuse = null;
  records = {};
  closed = [];
  sessionStorage.clear();
  rules = {
    booking_window_days: 90,
    minimum_notice_minutes: 60,
    approval_threshold: 8,
    change_cutoff_minutes: null,
    arrival_interval_minutes: 15,
    largest_online_party: 20,
  };
  week = {
    languages: ["fr", "en"],
    days: [1, 2, 3, 4, 5, 6, 7].map((weekday) => ({
      weekday,
      seatings:
        weekday >= 3
          ? [
              {
                name: { fr: "Dîner", en: "Dinner" },
                starts: "19:00",
                last_arrival: "21:30",
                ends: "23:00",
              },
            ]
          : [],
    })),
  };
  lay = {
    languages: ["fr", "en"],
    areas: [{ id: "a1", name: { fr: "Salle", en: "Room" } }],
    tables: [
      { id: "t1", area: "a1", name: "T1", party_sizes: { min: 2, max: 4 } },
      { id: "t2", area: "a1", name: "T2", party_sizes: { min: 2, max: 4 } },
    ],
    combinations: [],
  };
  prof = {
    languages: ["fr", "en"],
    cuisines: [
      { key: "belgian", label: "Belge" },
      { key: "french", label: "Française" },
    ],
    features: [{ key: "terrace", label: "Terrasse" }],
    profile: {
      cuisines: [],
      features: [],
      price_range: null,
      speciality: {},
      description: {},
      address: null,
      location: null,
      phone: null,
      email: null,
      website: null,
      listed: true,
      booking_note: {},
      confirmation_note: {},
      cancellation_policy: {},
    },
  };
  team = [
    {
      person: "p1",
      name: "Marie",
      email: "marie@chezmarie.be",
      role: "manager",
      invited_at: "2026-11-01T10:00:00Z",
      joined_at: "2026-11-01T11:00:00Z",
    },
  ];
  tablets = [
    {
      id: "d1",
      name: "Accueil",
      paired_at: "2026-11-02T10:00:00Z",
      last_seen_at: "2026-12-05T18:00:00Z",
      revoked_at: null,
    },
  ];
  mail = {
    email: null,
    new_bookings: true,
    changes: true,
    cancellations: true,
    morning_summary: true,
  };
  log = [
    {
      id: "e2",
      at: "2026-12-05T18:30:00Z",
      by: { kind: "paired_device", device: "d1" },
      action: "booking.created",
      details: {},
    },
    {
      id: "e1",
      at: "2026-12-04T09:00:00Z",
      by: { kind: "member", person: "p1", name: "Marie" },
      action: "booking_rules.changed",
      details: {},
    },
  ];
  days = {};
  vi.stubGlobal(
    "fetch",
    vi.fn(async (url: string, init: RequestInit = {}) => {
      const method = init.method ?? "GET";
      calls.push(`${method} ${url}`);
      if (url === "/api/me")
        return me ? reply(200, me) : reply(401, { error: "unauthorized" });
      if (url === "/auth/pair") {
        const { code } = JSON.parse(String(init.body));
        if (code !== "K7Q4-M2XP") return reply(400, { error: "invalid" });
        pairedWith = CHEZ_MARIE;
        return reply(200, { restaurant: CHEZ_MARIE, name: "Accueil" });
      }
      const acting = url.match(/^\/api\/restaurants\/([^/]+)\/acting$/);
      if (acting)
        return acting[1] === pairedWith
          ? reply(200, { role: "device", may_make_sensitive_change: false })
          : reply(401, { error: "unauthorized" });
      const day = url.match(/^\/api\/restaurants\/([^/]+)\/day\?date=(.+)$/);
      if (day) return reply(200, days[day[1]] ?? dayOf(day[1], []));
      const people = url.match(
        /\/(members|devices|emails|audit-log)(\/[^/?]+)?(\/pairings)?(\?.*)?$/,
      );
      if (people) {
        const [, kind, id, pairing] = people;
        if (method === "GET")
          return reply(
            200,
            { members: team, devices: tablets, emails: mail, "audit-log": log }[
              kind
            ],
          );
        const body = init.body ? JSON.parse(String(init.body)) : undefined;
        sent.push({ method, url, body });
        if (refuse)
          return reply(409, {
            error: refuse,
            message: "the last Manager stays one",
          });
        if (kind === "emails") {
          mail = body;
          return reply(200, mail);
        }
        if (kind === "members" && method === "POST") {
          team.push({
            person: "p2",
            name: body.name,
            email: body.email,
            role: body.role,
            invited_at: "2026-12-05T18:00:00Z",
            joined_at: null,
          });
          return reply(201, { person: "p2", account: "created" });
        }
        if (kind === "members" && method === "PATCH")
          team.find((m) => `/${m.person}` === id)!.role = body.role;
        if (kind === "members" && method === "DELETE")
          team = team.filter((m) => `/${m.person}` !== id);
        if (pairing || id === "/pairings")
          return reply(201, {
            code: "TEST-CODE",
            expires_at: "2026-12-05T18:10:00Z",
          });
        if (kind === "devices" && method === "DELETE")
          tablets.find((d) => `/${d.id}` === id)!.revoked_at =
            "2026-12-05T18:05:00Z";
        return new Response(null, { status: 204 });
      }
      const setup = url.match(
        /\/(layout|areas|tables|combinations|profile)(\/[^/?]+)?(\?.*)?$/,
      );
      if (setup) {
        const [, kind, id] = setup;
        if (method === "GET")
          return reply(200, kind === "profile" ? prof : lay);
        const body = init.body ? JSON.parse(String(init.body)) : undefined;
        sent.push({ method, url, body });
        if (refuse) return reply(409, { error: refuse, message: "refused" });
        if (kind === "profile") {
          prof.profile = body;
          return reply(200, prof);
        }
        if (kind === "tables" && method === "POST")
          lay.tables.push({
            id: `t${lay.tables.length + 1}`,
            area: body.area,
            name: body.name,
            party_sizes: { min: body.min, max: body.max },
          });
        if (kind === "tables" && method === "PATCH")
          lay.tables.find((t) => `/${t.id}` === id)!.party_sizes = body;
        if (kind === "tables" && method === "DELETE")
          lay.tables = lay.tables.filter((t) => `/${t.id}` !== id);
        if (kind === "combinations" && method === "POST")
          lay.combinations.push({
            id: "c1",
            area: "a1",
            name: body.name,
            tables: body.tables,
            party_sizes: { min: body.min, max: body.max },
          });
        if (kind === "areas") lay.areas.push({ id: "a2", name: body.name });
        return method === "POST"
          ? reply(201, {})
          : new Response(null, { status: 204 });
      }
      if (url.endsWith("/rules") || url.match(/\/schedule(\/\d)?$/)) {
        if (method === "GET")
          return reply(200, url.endsWith("/rules") ? rules : week);
        const body = JSON.parse(String(init.body));
        sent.push({ method, url, body });
        if (refuse) return reply(403, { error: refuse, message: "refused" });
        if (url.endsWith("/rules")) {
          rules = body;
          return reply(200, rules);
        }
        const n = Number(url.slice(-1));
        week.days[n - 1].seatings = body.map(
          (x: { last_arrival: string | null }) => ({
            ...x,
            last_arrival: x.last_arrival ?? "21:30",
          }),
        );
        return reply(200, week);
      }
      if (url.endsWith("/closures") && method === "GET")
        return reply(200, closed);
      if (url.endsWith("/closures") && method === "POST") {
        const body = JSON.parse(String(init.body));
        sent.push({ method, url, body });
        if (refuse) return reply(409, { error: refuse, message: "refused" });
        closed.push({ id: `c${closed.length}`, seatings: [], ...body });
        return reply(201, { id: "c" });
      }
      const closure = url.match(/\/closures\/([^/?]+)$/);
      if (closure && method === "DELETE") {
        sent.push({ method, url, body: undefined });
        closed = closed.filter((c) => c.id !== closure[1]);
        return new Response(null, { status: 204 });
      }
      const search = url.match(/\/guests\?q=(.*)$/);
      if (search) {
        const q = decodeURIComponent(search[1]).toLowerCase();
        return reply(
          200,
          Object.values(records)
            .map((r) => r.guest)
            .filter((g) => g.name.toLowerCase().includes(q)),
        );
      }
      const guest = url.match(/\/guests\/([^/?]+)$/);
      if (guest && method === "GET") return reply(200, records[guest[1]]);
      if (guest && method === "DELETE") {
        sent.push({ method, url, body: undefined });
        if (refuse)
          return reply(refuse === "invalid" ? 422 : 403, {
            error: refuse,
            message: "refused",
          });
        delete records[guest[1]];
        return new Response(null, { status: 204 });
      }
      if (guest && method === "PATCH") {
        const change = JSON.parse(String(init.body));
        sent.push({ method, url, body: change });
        const r = records[guest[1]];
        r.guest = { ...r.guest, ...change };
        return reply(200, r);
      }
      if (url.startsWith("/api/restaurants/") && method !== "GET") {
        sent.push({
          method,
          url,
          body: init.body ? JSON.parse(String(init.body)) : undefined,
        });
        if (refuse) return reply(409, { error: refuse, message: "refused" });
        return reply(url.endsWith("/bookings") ? 201 : 200, booking({}));
      }
      return reply(404, { error: "not_found" });
    }),
  );
});

afterEach(() => vi.unstubAllGlobals());

describe("the Staff app", () => {
  it("pairs the restaurant's tablet with a manager's code and shows the day", async () => {
    days[CHEZ_MARIE] = dayOf("Chez Marie", [booking({ name: "Jan Peeters" })]);
    render(<App />);
    expect(
      await screen.findByRole("link", { name: "Se connecter" }),
    ).toHaveAttribute("href", "/auth/login?return_to=/");
    const user = userEvent.setup();
    await user.type(screen.getByLabelText("Code"), "WRONG");
    await user.click(screen.getByRole("button", { name: "Associer" }));
    expect(await screen.findByRole("alert")).toHaveTextContent(
      "n'est pas valable",
    );

    await user.clear(screen.getByLabelText("Code"));
    await user.type(screen.getByLabelText("Code"), "K7Q4-M2XP");
    await user.click(screen.getByRole("button", { name: "Associer" }));
    expect(await screen.findByText("Chez Marie")).toBeInTheDocument();
    expect(screen.getByText("Jan Peeters")).toBeInTheDocument();
    // A device has no one to log out.
    expect(screen.queryByRole("button", { name: "Se déconnecter" })).toBeNull();
    expect(localStorage.getItem("tablr.device")).toBe(CHEZ_MARIE);
  });

  it("a paired tablet opens straight on the day", async () => {
    localStorage.setItem("tablr.device", CHEZ_MARIE);
    pairedWith = CHEZ_MARIE;
    days[CHEZ_MARIE] = dayOf("Chez Marie", []);
    render(<App />);
    expect(await screen.findByText("Chez Marie")).toBeInTheDocument();
    expect(screen.getAllByText("Aucune réservation.")).toHaveLength(2);
  });

  it("an unpaired device forgets its restaurant", async () => {
    localStorage.setItem("tablr.device", CHEZ_MARIE);
    render(<App />);
    expect(
      await screen.findByRole("button", { name: "Associer" }),
    ).toBeInTheDocument();
    expect(localStorage.getItem("tablr.device")).toBeNull();
  });

  it("shows each seating with its covers, and tucks away ended bookings", async () => {
    me = {
      person: "p1",
      name: "Marie",
      language: "en",
      agency: false,
      recently_confirmed: false,
      restaurants: [{ id: CHEZ_MARIE, name: "Chez Marie", role: "manager" }],
    };
    days[CHEZ_MARIE] = dayOf("Chez Marie", [
      booking({
        arrival: "20:00",
        name: "Jan Peeters",
        party_size: 4,
        tables: ["t1", "t2"],
      }),
      booking({
        arrival: "19:15",
        name: null,
        party_size: 2,
        channel: "staff",
        note: "Window please",
      }),
      booking({
        arrival: "19:30",
        name: "Late Larry",
        status: "pending",
        tables: [],
      }),
      booking({ arrival: "21:00", name: "Gone Greta", status: "cancelled" }),
    ]);
    render(<App />);
    const dinner = await screen.findByRole("region", {
      name: "Dinner · 19:00–23:00",
    });
    expect(
      within(dinner).getByText("8 people · 3 bookings · 0 free tables"),
    ).toBeInTheDocument();
    const rows = within(dinner).getAllByRole("listitem");
    expect(rows.map((r) => r.getAttribute("aria-label"))).toEqual([
      "20:00 Jan Peeters",
      "19:15 No name",
      "19:30 Late Larry",
      "21:00 Gone Greta",
    ]);
    expect(within(rows[0]).getByText("T1 + T2")).toBeInTheDocument();
    expect(within(rows[1]).getByText("Window please")).toBeInTheDocument();
    expect(within(rows[2]).getByText("To accept")).toBeInTheDocument();
    expect(within(rows[2]).getByText("No table")).toBeInTheDocument();
    expect(
      within(dinner).getByText("Cancelled or declined (1)"),
    ).toBeInTheDocument();
    const lunch = screen.getByRole("region", { name: "Lunch · 12:00–14:30" });
    expect(within(lunch).getByText("No bookings.")).toBeInTheDocument();
  });

  it("moves between days and remembers the day in the address", async () => {
    me = {
      person: "p1",
      name: "Marie",
      language: "fr",
      agency: false,
      recently_confirmed: false,
      restaurants: [{ id: CHEZ_MARIE, name: "Chez Marie", role: "staff" }],
    };
    days[CHEZ_MARIE] = dayOf("Chez Marie", []);
    render(<App />);
    await screen.findByText("Chez Marie");
    const user = userEvent.setup();
    await user.click(screen.getByRole("button", { name: "Jour suivant" }));
    const tomorrow = new Date(`${today()}T00:00:00Z`);
    tomorrow.setUTCDate(tomorrow.getUTCDate() + 1);
    const t = tomorrow.toISOString().slice(0, 10);
    await waitFor(() => expect(location.search).toBe(`?date=${t}`));
    expect(calls).toContain(`GET /api/restaurants/${CHEZ_MARIE}/day?date=${t}`);
    await user.click(screen.getByRole("button", { name: "Aujourd'hui" }));
    await waitFor(() => expect(location.search).toBe(`?date=${today()}`));
  });

  it("a person in two restaurants switches between them", async () => {
    me = {
      person: "p1",
      name: "Marie",
      language: "fr",
      agency: false,
      recently_confirmed: false,
      restaurants: [
        { id: CHEZ_MARIE, name: "Chez Marie", role: "manager" },
        { id: BISTRO, name: "Le Bistro", role: "staff" },
      ],
    };
    days[CHEZ_MARIE] = dayOf("Chez Marie", []);
    days[BISTRO] = dayOf("Le Bistro", [booking({ name: "Paul Martin" })]);
    render(<App />);
    await screen.findByText("Chez Marie", { selector: "span" });
    await userEvent
      .setup()
      .selectOptions(screen.getByLabelText("Restaurant"), BISTRO);
    expect(await screen.findByText("Paul Martin")).toBeInTheDocument();
    expect(localStorage.getItem("tablr.restaurant")).toBe(BISTRO);
  });
});

describe("booking actions", () => {
  const B = `/api/restaurants/${CHEZ_MARIE}/bookings`;
  const tablet = (bookings: StaffBooking[]) => {
    localStorage.setItem("tablr.device", CHEZ_MARIE);
    pairedWith = CHEZ_MARIE;
    days[CHEZ_MARIE] = dayOf("Chez Marie", bookings);
    days[CHEZ_MARIE].tables.push({
      id: "t3",
      area: "a1",
      name: "T3",
      min: 2,
      max: 4,
    });
    render(<App />);
  };
  const openRow = async (label: string) => {
    const row = await screen.findByRole("listitem", { name: label });
    await userEvent.setup().click(within(row).getByRole("button"));
    return screen.getByRole("dialog");
  };

  it("accepts a pending booking", async () => {
    const b = booking({ status: "pending", name: "Late Larry" });
    tablet([b]);
    const sheet = await openRow("19:30 Late Larry");
    await userEvent
      .setup()
      .click(within(sheet).getByRole("button", { name: "Accepter" }));
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
    expect(sent).toEqual([
      { method: "POST", url: `${B}/${b.id}/confirm`, body: {} },
    ]);
  });

  it("accepts a large party at the tables staff choose, free ones only", async () => {
    const big = booking({
      status: "pending",
      name: "Big Party",
      party_size: 4,
      tables: [],
    });
    const other = booking({
      arrival: "20:00",
      name: "Jan Peeters",
      tables: ["t1"],
    });
    tablet([big, other]);
    const sheet = await openRow("19:30 Big Party");
    const user = userEvent.setup();
    await user.click(within(sheet).getByRole("button", { name: "Accepter" }));
    expect(within(sheet).getByRole("button", { name: /T1/ })).toBeDisabled();
    await user.click(within(sheet).getByRole("button", { name: /T2/ }));
    expect(
      within(sheet).getByText(/ne suffisent pas pour 4/),
    ).toBeInTheDocument();
    expect(
      within(sheet).getByRole("button", { name: "Accepter à ces tables" }),
    ).toBeDisabled();
    await user.click(within(sheet).getByRole("button", { name: /T3/ }));
    await user.click(
      within(sheet).getByRole("button", { name: "Accepter à ces tables" }),
    );
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
    expect(sent).toEqual([
      {
        method: "POST",
        url: `${B}/${big.id}/confirm`,
        body: { tables: ["t2", "t3"] },
      },
    ]);
  });

  it("moves a booking to other tables", async () => {
    const b = booking({ name: "Jan Peeters", tables: ["t1"] });
    tablet([b]);
    const sheet = await openRow("19:30 Jan Peeters");
    const user = userEvent.setup();
    await user.click(
      within(sheet).getByRole("button", { name: "Changer de table" }),
    );
    await user.click(within(sheet).getByRole("button", { name: /T1/ }));
    await user.click(within(sheet).getByRole("button", { name: /T2/ }));
    await user.click(
      within(sheet).getByRole("button", { name: "Installer ici" }),
    );
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
    expect(sent).toEqual([
      { method: "PUT", url: `${B}/${b.id}/tables`, body: { tables: ["t2"] } },
    ]);
  });

  it("cancels only after asking, and says why a change is refused", async () => {
    const b = booking({ name: "Jan Peeters", email: "jan@example.be" });
    tablet([b]);
    const sheet = await openRow("19:30 Jan Peeters");
    const user = userEvent.setup();
    await user.click(
      within(sheet).getByRole("button", { name: "Annuler la réservation" }),
    );
    expect(
      within(sheet).getByText("Le client en est informé par email."),
    ).toBeInTheDocument();
    expect(sent).toEqual([]);
    refuse = "too_late";
    await user.click(
      within(sheet).getByRole("button", { name: "Annuler la réservation" }),
    );
    expect(await within(sheet).findByRole("alert")).toHaveTextContent(
      "trop tard",
    );
    refuse = null;
    await user.click(
      within(sheet).getByRole("button", { name: "Annuler la réservation" }),
    );
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
    expect(sent.map((c) => c.url)).toEqual([
      `${B}/${b.id}/cancel`,
      `${B}/${b.id}/cancel`,
    ]);
  });

  it("marks arrivals once the seating has started, not before", async () => {
    const past = booking({ name: "Past Paul", date: addDays(today(), -1) });
    tablet([
      past,
      booking({
        name: "Future Fran",
        date: addDays(today(), 1),
        arrival: "20:00",
      }),
    ]);
    let sheet = await openRow("20:00 Future Fran");
    expect(within(sheet).queryByRole("button", { name: "Arrivé" })).toBeNull();
    const user = userEvent.setup();
    await user.click(within(sheet).getByRole("button", { name: "Fermer" }));
    sheet = await openRow("19:30 Past Paul");
    await user.click(within(sheet).getByRole("button", { name: "Arrivé" }));
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
    expect(sent).toEqual([
      {
        method: "PUT",
        url: `${B}/${past.id}/outcome`,
        body: { outcome: "arrived" },
      },
    ]);
  });

  it("books by phone, and seats a walk-in now with nothing but a party size", async () => {
    tablet([]);
    const user = userEvent.setup();
    await user.click(
      await screen.findByRole("button", { name: /Réservation/ }),
    );
    let sheet = screen.getByRole("dialog", { name: "Nouvelle réservation" });
    await user.type(within(sheet).getByLabelText("Heure d'arrivée"), "20:15");
    await user.clear(within(sheet).getByLabelText("Personnes"));
    await user.type(within(sheet).getByLabelText("Personnes"), "5");
    await user.type(within(sheet).getByLabelText("Nom"), "Sophie Lambert");
    await user.type(within(sheet).getByLabelText(/Téléphone/), "0476 11 22 33");
    refuse = "full";
    await user.click(within(sheet).getByRole("button", { name: "Réserver" }));
    expect(await within(sheet).findByRole("alert")).toHaveTextContent(
      "Plus de table libre",
    );
    expect(sent[0].body).toEqual({
      date: today(),
      arrival: "20:15",
      party_size: 5,
      name: "Sophie Lambert",
      phone: "0476 11 22 33",
    });

    refuse = null;
    sent = [];
    await user.click(within(sheet).getByRole("button", { name: "Fermer" }));
    await user.click(
      screen.getByRole("button", { name: "Client sans réservation" }),
    );
    sheet = screen.getByRole("dialog", { name: "Client sans réservation" });
    expect(within(sheet).getByLabelText("Heure d'arrivée")).toHaveValue(
      nowTime(),
    );
    expect(within(sheet).queryByLabelText(/Email/)).toBeNull();
    await user.click(within(sheet).getByRole("button", { name: "Installer" }));
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
    expect(sent).toEqual([
      {
        method: "POST",
        url: B,
        body: { date: today(), arrival: nowTime(), party_size: 2 },
      },
    ]);
  });

  it("offers no walk-in on another day", async () => {
    history.replaceState(null, "", `/?date=${addDays(today(), 3)}`);
    tablet([]);
    await screen.findByRole("button", { name: /Réservation/ });
    expect(
      screen.queryByRole("button", { name: "Client sans réservation" }),
    ).toBeNull();
  });
});

describe("during service", () => {
  const tablet = (bookings: StaffBooking[]) => {
    localStorage.setItem("tablr.device", CHEZ_MARIE);
    pairedWith = CHEZ_MARIE;
    days[CHEZ_MARIE] = dayOf("Chez Marie", bookings);
    render(<App />);
  };

  it("counts the bookings waiting for an answer", async () => {
    tablet([
      booking({ status: "pending", name: "A" }),
      booking({ status: "pending", name: "B", arrival: "20:00" }),
      booking({ name: "C", arrival: "20:30" }),
    ]);
    expect(await screen.findByText("2 à accepter")).toBeInTheDocument();
  });

  it("cancels a whole seating after asking", async () => {
    tablet([
      booking({ name: "A" }),
      booking({ name: "B", arrival: "20:00", status: "cancelled" }),
    ]);
    const soir = await screen.findByRole("region", {
      name: "Soir · 19:00–23:00",
    });
    const user = userEvent.setup();
    await user.click(
      within(soir).getByRole("button", { name: "Annuler le service" }),
    );
    const sheet = screen.getByRole("dialog");
    expect(
      within(sheet).getByText("Annuler la réservation de Soir · 19:00–23:00 ?"),
    ).toBeInTheDocument();
    await user.click(
      within(sheet).getByRole("button", { name: "Annuler le service" }),
    );
    // Then it offers to close the Seating, so no one books it again.
    expect(
      await within(sheet).findByText("Fermer aussi le service ?"),
    ).toBeInTheDocument();
    await user.type(within(sheet).getByLabelText(/Motif/), "Panne de cuisine");
    await user.click(
      within(sheet).getByRole("button", { name: "Fermer le service" }),
    );
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
    expect(sent).toEqual([
      {
        method: "POST",
        url: `/api/restaurants/${CHEZ_MARIE}/seatings/cancel`,
        body: { date: today(), starts: "19:00" },
      },
      {
        method: "POST",
        url: `/api/restaurants/${CHEZ_MARIE}/seatings/close`,
        body: { date: today(), starts: "19:00", note: "Panne de cuisine" },
      },
    ]);
    // Nothing to cancel at lunch: it can be closed straight away.
    const midi = screen.getByRole("region", { name: "Midi · 12:00–14:30" });
    expect(
      within(midi).queryByRole("button", { name: "Annuler le service" }),
    ).toBeNull();
    expect(
      within(midi).getByRole("button", { name: "Fermer le service" }),
    ).toBeInTheDocument();
  });

  it("closes days ahead, says when bookings are in the way, and reopens", async () => {
    tablet([]);
    const user = userEvent.setup();
    await user.click(await screen.findByRole("button", { name: "Fermetures" }));
    const sheet = screen.getByRole("dialog", { name: "Fermetures à venir" });
    expect(
      await within(sheet).findByText("Aucune fermeture prévue."),
    ).toBeInTheDocument();
    const first = within(sheet).getByLabelText("Premier jour");
    const last = within(sheet).getByLabelText("Dernier jour");
    await user.clear(first);
    await user.type(first, "2027-08-01");
    await user.clear(last);
    await user.type(last, "2027-08-14");
    await user.type(within(sheet).getByLabelText(/Motif/), "Congés");
    refuse = "affects_bookings";
    await user.click(
      within(sheet).getByRole("button", { name: "Ajouter une fermeture" }),
    );
    expect(await within(sheet).findByRole("alert")).toHaveTextContent(
      "Des réservations restent sur ces jours : annulez-les d'abord.",
    );
    refuse = null;
    await user.click(
      within(sheet).getByRole("button", { name: "Ajouter une fermeture" }),
    );
    const row = await within(sheet).findByRole("listitem", {
      name: "Du dimanche 1 août au samedi 14 août",
    });
    expect(within(row).getByText("Fermé · Congés")).toBeInTheDocument();
    await user.click(within(row).getByRole("button", { name: "Rouvrir" }));
    expect(
      await within(sheet).findByText("Aucune fermeture prévue."),
    ).toBeInTheDocument();
    expect(sent.map((x) => x.method)).toEqual(["POST", "POST", "DELETE"]);
    expect(sent[1].body).toEqual({
      first: "2027-08-01",
      last: "2027-08-14",
      note: "Congés",
    });
  });

  it("marks bookings that arrive during service as new until opened", async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true });
    try {
      tablet([booking({ name: "Already There" })]);
      await screen.findByText("Already There");
      expect(screen.queryByText("Nouveau")).toBeNull();
      days[CHEZ_MARIE].bookings.push(
        booking({ name: "Just Booked", arrival: "20:00" }),
      );
      await vi.advanceTimersByTimeAsync(30_000);
      const row = await screen.findByRole("listitem", {
        name: "20:00 Just Booked",
      });
      expect(within(row).getByText("Nouveau")).toBeInTheDocument();
      expect(
        within(
          screen.getByRole("listitem", { name: "19:30 Already There" }),
        ).queryByText("Nouveau"),
      ).toBeNull();
      await userEvent
        .setup({ advanceTimers: vi.advanceTimersByTime })
        .click(within(row).getByRole("button"));
      expect(within(row).queryByText("Nouveau")).toBeNull();
    } finally {
      vi.useRealTimers();
    }
  });
});

describe("guest records", () => {
  const marie: GuestRecord = {
    guest: {
      id: "g-marie",
      name: "Marie Dubois",
      email: "marie@example.be",
      phone: "+32475123456",
      note: "Préfère la terrasse",
      visits: 3,
      no_shows: 1,
      cancellations: 0,
      last_visit: "2026-11-20",
    },
    language: "fr",
    history: [
      {
        id: "b1",
        date: "2026-11-20",
        arrival: "19:30",
        party_size: 2,
        status: "confirmed",
        outcome: "arrived",
        channel: "online",
      },
      {
        id: "b2",
        date: "2026-10-02",
        arrival: "20:00",
        party_size: 4,
        status: "confirmed",
        outcome: "no_show",
        channel: "staff",
      },
    ],
  };
  const tablet = (bookings: StaffBooking[]) => {
    localStorage.setItem("tablr.device", CHEZ_MARIE);
    pairedWith = CHEZ_MARIE;
    records = { [marie.guest.id]: structuredClone(marie) };
    days[CHEZ_MARIE] = dayOf("Chez Marie", bookings);
    render(<App />);
  };

  it("shows a guest's track record and note on the day and in the booking", async () => {
    tablet([
      booking({
        name: "Marie D.",
        guest: {
          id: "g-marie",
          name: "Marie Dubois",
          note: "Préfère la terrasse",
          visits: 3,
          no_shows: 1,
        },
      }),
    ]);
    const row = await screen.findByRole("listitem", { name: "19:30 Marie D." });
    expect(within(row).getByText("Préfère la terrasse")).toBeInTheDocument();
    expect(within(row).getByText("1 absence")).toBeInTheDocument();
    const user = userEvent.setup();
    await user.click(within(row).getByRole("button"));
    const sheet = screen.getByRole("dialog");
    expect(
      within(sheet).getByText("3 visites · 1 absence · Fiche : Marie Dubois"),
    ).toBeInTheDocument();
    await user.click(
      within(sheet).getByRole("button", { name: "Fiche client" }),
    );
    expect(
      await within(sheet).findByText(/Dernière visite : vendredi 20 novembre/),
    ).toBeInTheDocument();
    expect(within(sheet).getAllByRole("listitem")).toHaveLength(2);
  });

  it("finds a guest and corrects their record", async () => {
    tablet([]);
    const user = userEvent.setup();
    await user.click(await screen.findByRole("button", { name: "Clients" }));
    const sheet = screen.getByRole("dialog", { name: "Clients" });
    await user.type(
      within(sheet).getByLabelText("Nom, email ou téléphone"),
      "zzz",
    );
    expect(
      await within(sheet).findByText("Aucun client trouvé."),
    ).toBeInTheDocument();
    await user.clear(within(sheet).getByLabelText("Nom, email ou téléphone"));
    await user.type(
      within(sheet).getByLabelText("Nom, email ou téléphone"),
      "dubois",
    );
    await user.click(
      await within(sheet).findByRole("button", { name: /Marie Dubois/ }),
    );
    const record = await screen.findByRole("dialog", { name: "Fiche client" });
    await user.click(
      await within(record).findByRole("button", { name: "Modifier la fiche" }),
    );
    const note = within(record).getByLabelText("Note sur le client");
    await user.clear(note);
    await user.type(note, "Allergique aux crustacés");
    await user.click(
      within(record).getByRole("button", { name: "Enregistrer" }),
    );
    expect(
      await within(record).findByText("Allergique aux crustacés"),
    ).toBeInTheDocument();
    expect(sent).toEqual([
      {
        method: "PATCH",
        url: `/api/restaurants/${CHEZ_MARIE}/guests/g-marie`,
        body: {
          name: "Marie Dubois",
          phone: "+32475123456",
          email: "marie@example.be",
          note: "Allergique aux crustacés",
        },
      },
    ]);
  });

  const signedIn = (role: "manager" | "staff") => {
    me = {
      person: "p1",
      name: "Marie",
      language: "fr",
      agency: false,
      recently_confirmed: true,
      restaurants: [{ id: CHEZ_MARIE, name: "Chez Marie", role }],
    };
    records = { [marie.guest.id]: structuredClone(marie) };
    days[CHEZ_MARIE] = dayOf("Chez Marie", []);
    render(<App />);
  };

  it("are deleted by managers only", async () => {
    signedIn("staff");
    const user = userEvent.setup();
    await user.click(await screen.findByRole("button", { name: "Clients" }));
    await user.click(
      await screen.findByRole("button", { name: /Marie Dubois/ }),
    );
    const record = await screen.findByRole("dialog", { name: "Fiche client" });
    await within(record).findByRole("button", { name: "Modifier la fiche" });
    expect(
      within(record).queryByRole("button", { name: "Supprimer ce client" }),
    ).toBeNull();
  });

  it("lets a manager delete a guest at their request", async () => {
    signedIn("manager");
    const user = userEvent.setup();
    await user.click(await screen.findByRole("button", { name: "Clients" }));
    await user.click(
      await screen.findByRole("button", { name: /Marie Dubois/ }),
    );
    const record = await screen.findByRole("dialog", { name: "Fiche client" });
    await user.click(
      await within(record).findByRole("button", {
        name: "Supprimer ce client",
      }),
    );
    // A Booking to come stands in the way.
    refuse = "invalid";
    await user.click(
      within(record).getByRole("button", { name: "Supprimer définitivement" }),
    );
    expect(await within(record).findByRole("alert")).toHaveTextContent(
      "annulez-les d'abord",
    );
    refuse = null;
    await user.click(
      within(record).getByRole("button", { name: "Supprimer définitivement" }),
    );
    const list = await screen.findByRole("dialog", { name: "Clients" });
    expect(within(list).getByRole("status")).toHaveTextContent(
      "Client supprimé.",
    );
    expect(
      within(list).queryByRole("button", { name: /Marie Dubois/ }),
    ).toBeNull();
    expect(sent.filter((r) => r.method === "DELETE")).toHaveLength(2);
  });
});

describe("settings", () => {
  const manager = (
    recently_confirmed: boolean,
    role: "manager" | "staff" = "manager",
  ) => {
    me = {
      person: "p1",
      name: "Marie",
      language: "fr",
      agency: false,
      recently_confirmed,
      restaurants: [{ id: CHEZ_MARIE, name: "Chez Marie", role }],
    };
    render(<App />);
  };

  it("are for managers only", async () => {
    manager(true, "staff");
    await screen.findByRole("button", { name: "Clients" });
    expect(screen.queryByRole("button", { name: "Réglages" })).toBeNull();
  });

  it("let a confirmed manager change the booking rules", async () => {
    manager(true);
    const user = userEvent.setup();
    await user.click(await screen.findByRole("button", { name: "Réglages" }));
    expect(location.search).toContain("settings=rules");
    const from = await screen.findByLabelText(
      "Accepter à la main les grands groupes",
      {
        selector: "input[type=number]",
      },
    );
    await user.clear(from);
    await user.type(from, "10");
    await user.click(
      screen.getByLabelText("Bloquer les modifications des clients"),
    );
    await user.click(screen.getByRole("button", { name: "Enregistrer" }));
    expect(await screen.findByRole("status")).toHaveTextContent("Enregistré.");
    expect(sent).toEqual([
      {
        method: "PUT",
        url: `/api/restaurants/${CHEZ_MARIE}/rules`,
        body: { ...rules, approval_threshold: 10, change_cutoff_minutes: 120 },
      },
    ]);
    await user.click(screen.getByRole("button", { name: "Retour au service" }));
    expect(
      await screen.findByRole("button", { name: "Réglages" }),
    ).toBeInTheDocument();
    expect(location.search).not.toContain("settings");
  });

  it("ask an unconfirmed manager to confirm first", async () => {
    manager(false);
    const user = userEvent.setup();
    await user.click(await screen.findByRole("button", { name: "Réglages" }));
    expect(
      await screen.findByText(
        "Pour modifier les réglages, confirmez d'abord votre identité.",
      ),
    ).toBeInTheDocument();
    expect(await screen.findByLabelText("Réservable jusqu'à")).toBeDisabled();
    expect(screen.getByRole("button", { name: "Enregistrer" })).toBeDisabled();
  });

  it("keep a change when the confirmation lapsed meanwhile", async () => {
    manager(true);
    const user = userEvent.setup();
    await user.click(await screen.findByRole("button", { name: "Réglages" }));
    const window = await screen.findByLabelText("Réservable jusqu'à");
    await user.clear(window);
    await user.type(window, "60");
    refuse = "confirmation_required";
    await user.click(screen.getByRole("button", { name: "Enregistrer" }));
    expect(
      await screen.findByRole("button", { name: "Confirmer mon identité" }),
    ).toBeInTheDocument();
    expect(
      JSON.parse(sessionStorage.getItem("tablr.draft.rules")!),
    ).toMatchObject({
      booking_window_days: 60,
    });
  });

  it("let a manager change a day of the weekly schedule", async () => {
    manager(true);
    const user = userEvent.setup();
    await user.click(await screen.findByRole("button", { name: "Réglages" }));
    await user.click(screen.getByRole("button", { name: "Horaires" }));
    const friday = await screen.findByRole("listitem", { name: "vendredi" });
    expect(within(friday).getByText("Dîner 19:00–23:00")).toBeInTheDocument();
    expect(
      within(screen.getByRole("listitem", { name: "lundi" })).getByText(
        "Fermé",
      ),
    ).toBeInTheDocument();
    await user.click(within(friday).getByRole("button", { name: "Modifier" }));
    const form = screen.getByRole("form", { name: "vendredi" });
    await user.click(
      within(form).getByRole("button", { name: "Ajouter un service" }),
    );
    const lunch = within(form).getByRole("listitem", { name: "Nom 2" });
    await user.type(within(lunch).getByLabelText("Nom (FR)"), "Midi");
    const starts = within(lunch).getByLabelText("Début");
    await user.clear(starts);
    await user.type(starts, "12:00");
    const ends = within(lunch).getByLabelText("Fin");
    await user.clear(ends);
    await user.type(ends, "14:30");
    await user.click(within(form).getByRole("button", { name: "Enregistrer" }));
    const after = await screen.findByRole("listitem", { name: "vendredi" });
    expect(
      within(after).getByText("Dîner 19:00–23:00 · Midi 12:00–14:30"),
    ).toBeInTheDocument();
    expect(sent[0]).toEqual({
      method: "PUT",
      url: `/api/restaurants/${CHEZ_MARIE}/schedule/5`,
      body: [
        {
          name: { fr: "Dîner", en: "Dinner" },
          starts: "19:00",
          last_arrival: "21:30",
          ends: "23:00",
        },
        {
          name: { fr: "Midi" },
          starts: "12:00",
          last_arrival: null,
          ends: "14:30",
        },
      ],
    });
  });

  it("say when upcoming bookings stand in the way", async () => {
    manager(true);
    const user = userEvent.setup();
    await user.click(await screen.findByRole("button", { name: "Réglages" }));
    await user.click(screen.getByRole("button", { name: "Horaires" }));
    const friday = await screen.findByRole("listitem", { name: "vendredi" });
    await user.click(within(friday).getByRole("button", { name: "Modifier" }));
    const form = screen.getByRole("form", { name: "vendredi" });
    await user.click(within(form).getByRole("button", { name: "Retirer" }));
    refuse = "affects_bookings";
    await user.click(within(form).getByRole("button", { name: "Enregistrer" }));
    expect(await within(form).findByRole("alert")).toHaveTextContent(
      "Des réservations à venir en dépendent",
    );
  });
});

describe("layout and profile settings", () => {
  const open = async (tab: string) => {
    me = {
      person: "p1",
      name: "Marie",
      language: "fr",
      agency: false,
      recently_confirmed: true,
      restaurants: [{ id: CHEZ_MARIE, name: "Chez Marie", role: "manager" }],
    };
    render(<App />);
    const user = userEvent.setup();
    await user.click(await screen.findByRole("button", { name: "Réglages" }));
    await user.click(screen.getByRole("button", { name: tab }));
    return user;
  };

  it("add, resize, join and remove tables", async () => {
    const user = await open("Salle et tables");
    const salle = await screen.findByRole("region", { name: "Salle" });
    await user.type(within(salle).getByLabelText("Nom (Salle)"), "T3");
    await user.click(
      within(salle).getByRole("button", { name: "Ajouter une table" }),
    );
    expect(
      await within(salle).findByRole("listitem", { name: "T3" }),
    ).toBeInTheDocument();

    const t1 = within(salle).getByRole("listitem", { name: "T1" });
    const max = within(t1).getByLabelText("T1 à");
    await user.clear(max);
    await user.type(max, "6");
    await user.click(within(t1).getByRole("button", { name: "Enregistrer" }));

    await user.click(within(salle).getByLabelText("Joindre ces tables: T1"));
    await user.click(within(salle).getByLabelText("Joindre ces tables: T2"));
    await user.click(
      within(salle).getByRole("button", { name: "Joindre ces tables" }),
    );
    expect(
      await within(salle).findByRole("listitem", { name: "T1+T2" }),
    ).toBeInTheDocument();

    const t3 = within(salle).getByRole("listitem", { name: "T3" });
    await user.click(within(t3).getByRole("button", { name: "Retirer" }));
    await waitFor(() =>
      expect(within(salle).queryByRole("listitem", { name: "T3" })).toBeNull(),
    );
    expect(
      sent.map((x) => `${x.method} ${x.url.split("/").slice(4).join("/")}`),
    ).toEqual([
      "POST tables",
      "PATCH tables/t1",
      "POST combinations",
      "DELETE tables/t3",
    ]);
    expect(sent[0].body).toEqual({ area: "a1", name: "T3", min: 2, max: 4 });
    expect(sent[1].body).toEqual({ min: 2, max: 6 });
    expect(sent[2].body).toEqual({
      name: "T1+T2",
      tables: ["t1", "t2"],
      min: 5,
      max: 8,
    });
  });

  it("say why a table cannot go while it is booked", async () => {
    const user = await open("Salle et tables");
    const salle = await screen.findByRole("region", { name: "Salle" });
    refuse = "affects_bookings";
    const t2 = within(salle).getByRole("listitem", { name: "T2" });
    await user.click(within(t2).getByRole("button", { name: "Retirer" }));
    expect(await screen.findByRole("alert")).toHaveTextContent(
      "Des réservations à venir",
    );
  });

  it("save the profile with at most three cuisines", async () => {
    const user = await open("Profil");
    await user.click(await screen.findByLabelText("Belge"));
    await user.click(screen.getByLabelText("Terrasse"));
    await user.selectOptions(screen.getByLabelText("Gamme de prix"), "€€");
    await user.type(screen.getByLabelText("Spécialité (FR)"), "Moules-frites");
    await user.type(screen.getByLabelText("Ville"), "Bruxelles");
    await user.type(screen.getByLabelText("Latitude"), "50,8467");
    await user.type(screen.getByLabelText("Longitude"), "4.3525");
    await user.click(screen.getByLabelText("Visible dans l'annuaire Tablr"));
    await user.click(screen.getByRole("button", { name: "Enregistrer" }));
    expect(await screen.findByRole("status")).toHaveTextContent("Enregistré.");
    expect(sent[0].body).toMatchObject({
      cuisines: ["belgian"],
      features: ["terrace"],
      price_range: 2,
      speciality: { fr: "Moules-frites" },
      address: { street: "", postcode: "", city: "Bruxelles", country: "BE" },
      location: { latitude: 50.8467, longitude: 4.3525 },
      listed: false,
    });
  });
});

describe("team, tablets, emails and activity", () => {
  const open = async (tab: string) => {
    me = {
      person: "p1",
      name: "Marie",
      language: "fr",
      agency: false,
      recently_confirmed: true,
      restaurants: [{ id: CHEZ_MARIE, name: "Chez Marie", role: "manager" }],
    };
    render(<App />);
    const user = userEvent.setup();
    await user.click(await screen.findByRole("button", { name: "Réglages" }));
    await user.click(screen.getByRole("button", { name: tab }));
    return user;
  };

  it("invite someone, change their role, and remove them", async () => {
    const user = await open("Équipe");
    await screen.findByRole("listitem", { name: "Marie" });
    await user.type(screen.getByLabelText("Nom"), "Paul");
    await user.type(screen.getByLabelText("Email"), "paul@chezmarie.be");
    await user.click(screen.getByRole("button", { name: "Inviter" }));
    expect(await screen.findByRole("status")).toHaveTextContent(
      "Invitation envoyée",
    );
    const paul = await screen.findByRole("listitem", { name: "Paul" });
    expect(within(paul).getByText(/pas encore connecté/)).toBeInTheDocument();
    await user.selectOptions(
      within(paul).getByLabelText("Rôle: Paul"),
      "manager",
    );
    await user.click(within(paul).getByRole("button", { name: "Retirer" }));
    await waitFor(() =>
      expect(screen.queryByRole("listitem", { name: "Paul" })).toBeNull(),
    );
    expect(
      sent.map((x) => `${x.method} ${x.url.split("/").slice(4).join("/")}`),
    ).toEqual(["POST members", "PATCH members/p2", "DELETE members/p2"]);
    expect(sent[0].body).toEqual({
      name: "Paul",
      email: "paul@chezmarie.be",
      language: "fr",
      role: "staff",
    });
  });

  it("say why the last manager cannot be removed", async () => {
    const user = await open("Équipe");
    const marie = await screen.findByRole("listitem", { name: "Marie" });
    refuse = "last_manager";
    await user.click(within(marie).getByRole("button", { name: "Retirer" }));
    expect(await screen.findByRole("alert")).toHaveTextContent(
      "the last Manager stays one",
    );
  });

  it("pair a tablet with a code, and remove one", async () => {
    const user = await open("Tablettes");
    const accueil = await screen.findByRole("listitem", { name: "Accueil" });
    await user.type(screen.getByLabelText("Nom de la tablette"), "Bar");
    await user.click(
      screen.getByRole("button", { name: "Associer une tablette" }),
    );
    expect(await screen.findByText("TEST-CODE")).toBeInTheDocument();
    await user.click(
      within(accueil).getByRole("button", { name: "Retirer l'accès" }),
    );
    expect(
      await within(
        screen.getByRole("listitem", { name: "Accueil" }),
      ).findByText(/Retirée le/),
    ).toBeInTheDocument();
    expect(sent[0].body).toEqual({ name: "Bar" });
  });

  it("choose which emails go out, and where", async () => {
    const user = await open("Emails");
    await user.type(
      await screen.findByLabelText("Envoyer les emails à"),
      "salle@chezmarie.be",
    );
    await user.click(screen.getByLabelText("Modifications par les clients"));
    await user.click(screen.getByRole("button", { name: "Enregistrer" }));
    expect(await screen.findByRole("status")).toHaveTextContent("Enregistré.");
    expect(sent[0].body).toEqual({
      ...mail,
      email: "salle@chezmarie.be",
      changes: false,
    });
  });

  it("show who did what", async () => {
    await open("Historique");
    expect(await screen.findByText("Réservation créée")).toBeInTheDocument();
    expect(screen.getByText("Tablette « Accueil »")).toBeInTheDocument();
    expect(
      screen.getByText("Règles de réservation modifiées"),
    ).toBeInTheDocument();
    expect(screen.getByText("Marie")).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Plus ancien" })).toBeNull();
  });
});
