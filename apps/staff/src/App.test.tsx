import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { Day, Me, StaffBooking } from "./api";
import { App } from "./App";
import { today } from "./i18n";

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
      within(dinner).getByText("8 covers · 3 bookings"),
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
