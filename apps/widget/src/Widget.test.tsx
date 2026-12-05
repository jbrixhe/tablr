import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { GuestBooking, RestaurantInfo, SeatingChoice } from "./api";
import { addDays, today } from "./dates";
import { chooseLanguage } from "./i18n";
import { BookingWidget } from "./Widget";

const SERVER = "https://tablr.test";
const R = "0190a000-0000-7000-8000-000000000001";
const day = addDays(today("Europe/Brussels"), 10);

const info: RestaurantInfo = {
  name: "Chez Marie",
  languages: ["fr", "nl", "en"],
  time_zone: "Europe/Brussels",
  areas: [
    { id: "a-salle", name: { fr: "Salle", nl: "Zaal" } },
    { id: "a-terrasse", name: { fr: "Terrasse", nl: "Terras" } },
  ],
  largest_online_party: 12,
  booking_window_days: 90,
  phone: "+3221234567",
  booking_note: { fr: "Cuisine ouverte jusqu'à 22h." },
  cancellation_policy: { fr: "Merci de prévenir 24h à l'avance." },
  turnstile_site_key: null,
};

const dinner = (offer: SeatingChoice["offer"]): SeatingChoice => ({
  name: { fr: "Dîner", nl: "Diner" },
  arrival_times: ["19:00", "19:30", "20:00"],
  offer,
});

const booking: GuestBooking = {
  status: "confirmed",
  seating: { fr: "Dîner" },
  date: day,
  arrival: "19:30",
  party_size: 4,
  area: "a-terrasse",
  expires_at: null,
};

type Call = {
  method: string;
  path: string;
  body: unknown;
  auth: string | null;
};
let calls: Call[];
let answers: Record<string, () => Response>;

const json = (status: number, body: unknown) =>
  new Response(JSON.stringify(body), {
    status,
    headers: { "content-type": "application/json" },
  });

beforeEach(() => {
  calls = [];
  answers = {
    "GET ": () => json(200, info),
    "GET /availability": () => json(200, [dinner("book")]),
    "POST /bookings": () => json(201, { booking, manage_token: "tok-123" }),
    "GET /my-booking": () => json(200, booking),
    "DELETE /my-booking": () => json(200, { ...booking, status: "cancelled" }),
    "PATCH /my-booking": () =>
      json(200, { ...booking, arrival: "20:00", party_size: 3 }),
  };
  vi.stubGlobal(
    "fetch",
    vi.fn(async (url: string, init: RequestInit = {}) => {
      const method = init.method ?? "GET";
      const path = url.replace(`${SERVER}/api/public/restaurants/${R}`, "");
      const headers = (init.headers ?? {}) as Record<string, string>;
      calls.push({
        method,
        path,
        body: init.body ? JSON.parse(init.body as string) : null,
        auth: headers.authorization ?? null,
      });
      const answer = answers[`${method} ${path.split("?")[0]}`];
      return answer
        ? answer()
        : json(404, { error: "not_found", message: "?" });
    }),
  );
});

afterEach(() => vi.unstubAllGlobals());

describe("booking a table", () => {
  it("books from a Booking Link's choices and gives the Manage Link", async () => {
    const user = userEvent.setup();
    render(
      <BookingWidget
        server={SERVER}
        restaurant={R}
        lang="fr"
        date={day}
        party={4}
        area="a-terrasse"
      />,
    );

    // Pre-filled: 4 people, the terrace, the date.
    expect(
      await screen.findByRole("button", { name: "4 personnes" }),
    ).toHaveAttribute("aria-pressed", "true");
    expect(screen.getByRole("button", { name: "Terrasse" })).toHaveAttribute(
      "aria-pressed",
      "true",
    );
    await user.click(await screen.findByRole("button", { name: "19:30" }));
    expect(calls.find((c) => c.path.startsWith("/availability"))!.path).toBe(
      `/availability?date=${day}&party_size=4&area=a-terrasse`,
    );

    expect(
      screen.getByText("Cuisine ouverte jusqu'à 22h."),
    ).toBeInTheDocument();
    await user.type(screen.getByLabelText("Nom"), "Marie Dubois");
    await user.type(screen.getByLabelText("E-mail"), "marie@example.be");
    await user.type(screen.getByLabelText("Téléphone"), "0475 12 34 56");
    await user.type(
      screen.getByLabelText(/Un mot pour le restaurant/),
      "Anniversaire",
    );
    await user.click(screen.getByRole("button", { name: "Réserver" }));

    expect(
      await screen.findByText("C'est réservé ! À bientôt."),
    ).toBeInTheDocument();
    expect(calls.find((c) => c.method === "POST")!.body).toEqual({
      date: day,
      arrival: "19:30",
      party_size: 4,
      area: "a-terrasse",
      name: "Marie Dubois",
      email: "marie@example.be",
      phone: "0475 12 34 56",
      language: "fr",
      note: "Anniversaire",
      turnstile: null,
    });
    expect(
      screen.getByRole("link", { name: "Modifier ou annuler ma réservation" }),
    ).toHaveAttribute("href", `${SERVER}/book/${R}?lang=fr#manage=tok-123`);
  });

  it("says when the time was just taken, and lets the Guest pick another", async () => {
    const user = userEvent.setup();
    answers["POST /bookings"] = () =>
      json(409, { error: "full", message: "full" });
    render(
      <BookingWidget server={SERVER} restaurant={R} lang="fr" date={day} />,
    );
    await user.click(await screen.findByRole("button", { name: "19:30" }));
    await user.type(screen.getByLabelText("Nom"), "Marie");
    await user.type(screen.getByLabelText("E-mail"), "marie@example.be");
    await user.type(screen.getByLabelText("Téléphone"), "0475123456");
    await user.click(screen.getByRole("button", { name: "Réserver" }));
    expect(await screen.findByRole("alert")).toHaveTextContent(
      "Cette heure vient d'être prise",
    );
    expect(screen.getByRole("button", { name: "19:30" })).toHaveAttribute(
      "aria-pressed",
      "false",
    );
  });

  it("shows full Seatings and those on request", async () => {
    answers["GET /availability"] = () =>
      json(200, [
        { ...dinner("full"), name: { fr: "Déjeuner" } },
        dinner("request"),
      ]);
    render(
      <BookingWidget
        server={SERVER}
        restaurant={R}
        lang="fr"
        date={day}
        party={10}
      />,
    );
    expect(await screen.findByText(/Complet/)).toBeInTheDocument();
    expect(screen.getByText(/Sur demande/)).toBeInTheDocument();
    expect(screen.getAllByRole("button", { name: "19:30" })).toHaveLength(1);
  });

  it("speaks Dutch when asked", async () => {
    render(
      <BookingWidget server={SERVER} restaurant={R} lang="nl" date={day} />,
    );
    expect(await screen.findByText("Aantal personen")).toBeInTheDocument();
    expect(await screen.findByText("Diner")).toBeInTheDocument();
  });
});

describe("the Manage Link", () => {
  it("shows the Booking and cancels it after asking", async () => {
    const user = userEvent.setup();
    render(
      <BookingWidget
        server={SERVER}
        restaurant={R}
        lang="fr"
        manage="tok-123"
      />,
    );
    expect(await screen.findByText("Votre réservation")).toBeInTheDocument();
    expect(screen.getByText("Confirmée")).toBeInTheDocument();
    expect(calls.find((c) => c.path === "/my-booking")!.auth).toBe(
      "Bearer tok-123",
    );

    await user.click(
      screen.getByRole("button", { name: "Annuler la réservation" }),
    );
    await user.click(screen.getByRole("button", { name: "Oui, annuler" }));
    expect(
      await screen.findByText("Votre réservation est annulée."),
    ).toBeInTheDocument();
    expect(screen.getByText("Annulée")).toBeInTheDocument();
    expect(
      screen.queryByRole("button", { name: "Modifier" }),
    ).not.toBeInTheDocument();
  });

  it("lets the Guest confirm an AI Assistant's Booking", async () => {
    answers["GET /my-booking"] = () =>
      json(200, { ...booking, status: "unverified" });
    answers["POST /my-booking/verify"] = () => json(200, booking);
    const user = userEvent.setup();
    render(
      <BookingWidget
        server={SERVER}
        restaurant={R}
        lang="fr"
        manage="tok-123"
      />,
    );
    await user.click(
      await screen.findByRole("button", { name: "Confirmer ma réservation" }),
    );
    expect(await screen.findByText("Merci !")).toBeInTheDocument();
    expect(screen.getByText("Confirmée")).toBeInTheDocument();
    expect(calls.find((c) => c.path === "/my-booking/verify")!.auth).toBe(
      "Bearer tok-123",
    );
    expect(
      screen.queryByRole("button", { name: "Confirmer ma réservation" }),
    ).not.toBeInTheDocument();
  });

  it("changes the time and Party Size", async () => {
    const user = userEvent.setup();
    render(
      <BookingWidget
        server={SERVER}
        restaurant={R}
        lang="fr"
        manage="tok-123"
      />,
    );
    await user.click(await screen.findByRole("button", { name: "Modifier" }));
    await user.click(screen.getByRole("button", { name: "3 personnes" }));
    await user.click(await screen.findByRole("button", { name: "20:00" }));
    await user.click(screen.getByRole("button", { name: "Enregistrer" }));
    expect(
      await screen.findByText("Votre réservation est modifiée."),
    ).toBeInTheDocument();
    expect(calls.find((c) => c.method === "PATCH")!.body).toEqual({
      date: day,
      arrival: "20:00",
      party_size: 3,
    });
  });

  it("explains a link that opens nothing", async () => {
    answers["GET /my-booking"] = () =>
      json(404, { error: "not_found", message: "?" });
    render(
      <BookingWidget server={SERVER} restaurant={R} lang="fr" manage="wrong" />,
    );
    expect(await screen.findByRole("alert")).toHaveTextContent(
      "Réservation introuvable",
    );
  });
});

describe("the language", () => {
  it("prefers the one asked, then the browser's, among those offered", () => {
    expect(chooseLanguage(["fr", "nl"], "nl", ["en-GB"])).toBe("nl");
    expect(chooseLanguage(["fr", "nl"], "de", ["nl-BE", "en"])).toBe("nl");
    expect(chooseLanguage(["fr", "nl"], null, ["en-GB"])).toBe("fr");
  });
});

describe("<tablr-booking>", () => {
  it("renders inside its own Shadow DOM", async () => {
    await import("./element");
    const el = document.createElement("tablr-booking");
    el.setAttribute("server", SERVER);
    el.setAttribute("restaurant", R);
    el.setAttribute("lang", "fr");
    document.body.append(el);
    await waitFor(() =>
      expect(el.shadowRoot!.textContent).toContain("Nombre de personnes"),
    );
    expect(within(document.body).queryByText("Nombre de personnes")).toBeNull();
    el.remove();
  });
});
