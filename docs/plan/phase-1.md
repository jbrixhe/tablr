# Phase 1 plan: reservations

Phase 1 delivers table reservations for our client Restaurants: Guests book through the Booking Widget, Staff through the staff app, and AI Assistants through the public API. Terms follow [GLOSSARY.md](../../GLOSSARY.md); the decisions behind them are in [docs/adr](../adr).

**Phase 1 is done when** a pilot Restaurant runs a real week of service on Tablr: Guests book from its website and through an AI Assistant, Staff take phone bookings and walk-ins, everyone gets the right emails, and no Table is ever double-booked.

## Principles

- **Riskiest first.** The availability engine and the no-double-booking guarantee come before any UI.
- **The database enforces the invariants.** No double booking (ADR 0001) and Restaurant isolation (ADR 0005) live in PostgreSQL and are tested against a real database from the first table.
- **Deploy early.** A walking skeleton runs on the production server in Milestone 0, so infrastructure problems surface while they're cheap.
- **Vertical slices.** Each milestone ends with something that works end to end and can be demonstrated.

## Milestones

```mermaid
flowchart LR
    M0[M0 Foundations] --> M1[M1 Restaurant setup] --> M2[M2 Booking engine]
    M0 --> M3[M3 Identity and access]
    M2 --> M4[M4 Guest booking] --> M5[M5 Notifications]
    M2 --> M6a[M6 minimal staff app]
    M3 --> M6a
    M5 --> PC{{Pilot cut}}
    M6a --> PC
    PC --> M6b[M6 full staff app]
    PC --> M7[M7 AI Assistants and Directory]
    M6b --> M8[M8 Privacy, operations and pilot]
    M7 --> M8
```

M3 can run alongside M1 and M2 (the engine is tested with test Actors). M4 and the minimal staff app can overlap once M2 and M3 are done.

## Pilot cut

The smallest release a pilot Restaurant can run real service on, so that it starts taking real Bookings (and we start learning) long before phase 1 is complete.

| From         | In the pilot cut                                                                                                                                                                           | Later in phase 1                                                                     |
| ------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | ------------------------------------------------------------------------------------ |
| M0–M5        | Everything                                                                                                                                                                                 |                                                                                      |
| M6 Staff app | Day view per Seating; create a Booking (phone or walk-in); move it to other Tables; confirm or decline Pending Bookings; mark Arrived or No-show; cancel a Booking; use on a Paired Device | Guest records, settings screens for Managers, Memberships, Paired Devices, Audit Log |
| M7           |                                                                                                                                                                                            | Everything                                                                           |
| M8           | Backups with the restore test, alerts, the breach procedure, the data processing agreement signed with the pilot Restaurant                                                                | Anonymisation and Guest deletion, the remaining operations work                      |

Until the settings screens exist, the Agency sets the pilot Restaurant up (Tables, Seatings, Exceptions, rules, pairing its tablet, cancelling a whole Seating) through the API. The job erasing Booking notes 30 days after the visit must ship within 30 days of the pilot's first Booking.

**The pilot cut is done when** the pilot Restaurant has run two weeks of real service with Bookings from its website and by phone, and no Table has been double-booked.

### M0: Foundations and spikes ✅ (except the production skeleton, which waits for hosting)

Close the open questions and lay the groundwork everything else relies on.

- **Rauthy spike** ✅ go (ADR 0006): Rauthy 0.38.0 in Docker on Postgres; password and passkey logins against a test client; French and English login pages and emails; Agency passkey check in Tablr; self-service password reset; Agency recovery; per-client branding. Findings recorded in ADR 0006.
- **Server skeleton:** axum app, configuration from environment variables only, health endpoint, structured logs that never contain Guest data, OpenAPI generated from the code.
- **Database foundation:** SQLx with migrations; a test harness giving each test its own database; the `btree_gist` extension.
- **Isolation foundation (ADR 0005):** the Actor type, setting the current Restaurant at the start of each transaction, the privileged path for the Agency and background jobs, and a cross-Restaurant test harness that later milestones extend with every endpoint.
- **Crate layout (ADR 0004):**

  ```text
  crates/
  ├── server/         # binary: wiring, HTTP, config
  ├── platform/       # Actor, database access, isolation, outbox, errors
  ├── restaurants/    # setup: Areas, Tables, Combinations, Seatings, rules, Profile
  ├── availability/   # pure engine: no I/O
  ├── bookings/       # Booking lifecycle and holds
  ├── guests/         # Guest records, retention
  ├── identity/       # sessions, Memberships, Paired Devices, Audit Log
  ├── notifications/  # emails via Brevo
  └── directory/      # public API and Directory
  ```

- **Shared UI package (`packages/ui`):** shadcn/ui components on Base UI primitives with Tailwind v4, and the design tokens as CSS variables (colours, radius, font) so each Restaurant's look is a handful of values. Used by the staff app and the Booking Widget.
- **Production skeleton:** OVH VPS with the OVH firewall closed, Cloudflare Tunnel for HTTP and SSH (behind Cloudflare Access), PostgreSQL, secrets kept encrypted in the repository with SOPS and age and decrypted on the server at deploy time, and a deploy that ships the health endpoint.

**Demo:** `https://api.<domain>/health` answers through the Tunnel; CI is green; the spike verdict is written into ADR 0006.

Waiting for hosting and the domain: the production skeleton (OVH VPS, Cloudflare Tunnel and Access, SOPS secrets, the deploy), and with it the demo's health check through the Tunnel. Everything else in M0 is done.

### M1: Restaurant setup ✅

Everything a Restaurant needs to be bookable, as module code that takes an Actor, isolated per Restaurant and tested, plus a seed command; its HTTP endpoints arrive in M3 behind real logins, and the staff app UI in M6.

- Restaurants with time zone (default `Europe/Brussels`) and languages (French and English to start); Areas; Tables with minimum and maximum Party Size; Table Combinations.
- The Weekly Schedule of Seatings and Schedule Exceptions (closed, or different Seatings for a date or date range).
- Booking rules: Booking Window, Minimum Notice, Approval Threshold, Change Cutoff.
- The Restaurant Profile and Directory opt-out: cuisines (up to 3) and features from Tablr's fixed lists, translated by Tablr (Q72); price range € to €€€€; a speciality line and description per language; address with map coordinates entered at setup, for distance search (Q73); phone, email, website.
- Guest-facing texts per language: Booking Note, Confirmation Note, Cancellation Policy (Q74).

**Demo:** a seeded pilot-like Restaurant whose Seatings for any date (Weekly Schedule plus Exceptions) are returned correctly, including across a daylight-saving change.

### M2: Booking engine ✅

The heart of Tablr. Built and tested without any UI.

- **Availability (pure function):** for a date, Party Size and optional Requested Area, return the Seatings and arrival times with a fitting Table or Combination. Respects Booking Window and Minimum Notice for Guests, not for Staff.
- **Assignment:** smallest fitting Table or Combination within its minimum and maximum Party Size, in the Requested Area if any.
- **Guests (Q75):** within a Restaurant, the same email or phone number (stored as +32…) means the same Guest; if they point to different Guests, the email wins; nothing is merged automatically. Walk-ins without details stay anonymous.
- **One Booking per Seating online (Q76):** a Guest with an active Booking in a Seating is offered to change it instead; Staff may make several.
- **Largest Online Party (Q77):** a booking rule, default 20; Guests above it are asked to call. Staff are not limited.
- **Guest details (Q78):** online, a name, email and phone number are required; Staff need a name, or nothing for a walk-in. Phone numbers without a country code are read in the Restaurant's country.
- **Staff Bookings** are Confirmed, even from the Approval Threshold; a party too large for any Table is Confirmed without Tables, placed by Staff later.
- **Pending deadline:** declined automatically 24 hours after the request or 2 hours before the Seating, whichever is first, but never less than 30 minutes after the request.
- **One at a time:** Bookings of one Restaurant and day are made one after another (a transaction-level lock); the exclusion constraint on holds remains the last line of defence.
- **Oversized parties (Q71):** a Party Size no Table or Combination seats becomes a Pending Booking without Tables instead of "no availability"; Staff give it Tables (or decline it) when they confirm. Below that, the Approval Threshold (default 8, can be switched off) makes fitting parties Pending with their Tables held.
- **Holds (ADR 0001):** a Booking holds each of its Tables for its Hold Period (today the whole Seating), one row per Table with a time range. An exclusion constraint on (Table, overlapping Hold Period), limited to active holds, makes double booking impossible, including two Combinations sharing a Table.
- **Lifecycle:** Unverified (Expired if the Guest does not confirm within 15 minutes) → Pending (declined automatically after 24 hours or 2 hours before the Seating) or Confirmed → Cancelled or Declined; outcomes Arrived and No-show. Holds are released when a Booking leaves the active states, and on a No-show (Q79); changing a No-show back to Arrived holds the Tables again if they are still free. Guests cancel until the Seating starts, or until the Change Cutoff if set; Staff any time before an outcome. Overdue Bookings are ended every minute by the server.
- **Changes:** Party Size, date and Seating changes are re-checked like new Bookings and may become Pending; the Change Cutoff applies to Guests.
- **Setup changes:** changes that would affect existing Bookings are refused with the list of affected Bookings; bulk cancel of one Seating with a single message.
- **Tests:** property tests of the engine; a concurrency test firing many simultaneous Bookings at the last Table that must produce exactly one success.

**Demo:** a script books, changes and cancels against the seeded Restaurant; the concurrency test passes in CI. Run it with `just seed && just demo`.

### M3: Identity and access ✅ (except deployment, which waits for hosting)

- Rauthy deployed (Docker image, our Postgres, behind the Tunnel); Tablr as OIDC client, rejecting Agency logins without a passkey; Tablr's own server-side sessions (30-day sliding for Managers and Staff, 12 hours for the Agency).
- Memberships (Manager or Staff per Restaurant), invitations, the Agency role; Agency admin pages behind Cloudflare Access.
- Re-confirmation for Sensitive Actions.
- Paired Devices: pairing by a Manager, long-lived Staff sessions, revocation, last-seen.
- Audit Log for Sensitive Actions, logins and everything the Agency does in a Restaurant; readable by Managers.

**Demo:** a Manager is invited, sets a password and adds a passkey, pairs a tablet, and revokes it; the Audit Log shows each step; the cross-Restaurant test suite passes. Run it with `just auth && just db && just seed && just agency agency@tablr.test "Agence" && just invite "Restaurant Démo" marie@chezmarie.test Marie manager`, then `just run` and follow the emails in Mailcrab (http://localhost:1080).

Waiting for hosting: Rauthy deployed behind the Tunnel, and Cloudflare Access in front of the Agency's pages. Until the Agency has pages (M6), it uses `tablr-server agency` and `tablr-server invite`.

### M4: Guest booking (widget and Booking Link) ✅ (except edge rate limiting, which waits for hosting)

- Public booking API: availability, create, and a "manage my booking" token for change and cancel.
- Booking Widget: React with `packages/ui`, shipped as a web component in a Shadow DOM (its stylesheet injected into the shadow root), themed with CSS variables per Restaurant, translated, protected by Turnstile; also served as the hosted page behind the Booking Link (date, Party Size, Area and language pre-filled).
- The widget uses no pop-ups: an inline calendar, Party Size as buttons and arrival times as a grid of choices. Pop-ups would render outside the Shadow DOM, and inline controls are simpler on phones and for browser-driving AI agents.
- `<TablrBooking>` Astro component: widget tag plus schema.org data built from the Restaurant Profile and Weekly Schedule; rebuild webhook (Cloudflare Pages deploy hook) when they change.
- Rate limiting at the Cloudflare edge.

**Demo:** a Guest books from a test Astro site and from a Booking Link, then changes and cancels from the manage link. Run it with `just db && just run`, then `just demo-site` (http://localhost:4321) and a Booking Link such as http://localhost:8000/book/<id>?date=…&party=4&lang=en; the confirmation's Manage Link changes or cancels.

Waiting for hosting: rate limiting at the Cloudflare edge, real Turnstile keys, and each Restaurant's Cloudflare Pages deploy hook (`tablr-server site-hook <id> <url>`).

### M5: Notifications ✅ (except sending from each Restaurant's own domain, which waits for the Brevo account)

Done: the outbox and sending by SMTP with retries (5a); every Guest email (5a, 5b); the Restaurant's emails, its choices, request reminders and the morning summary (5c). See them all in Mailcrab with `just auth && just run`: the demo Restaurant's go to contact@demo.example.

Waiting for the Brevo account: verifying each Restaurant's domain with Brevo and adding its DNS records through the Cloudflare API, so its emails come from its own address (D39).

- Transactional outbox: emails are queued in the Booking's transaction and sent after commit.
- Brevo integration; each Restaurant's domain verified once, its DNS records added through the Cloudflare API; replies go to the Restaurant's own inbox.
- Guest emails, branded and translated: confirmation, "please confirm" (AI Assistant Bookings), request received, declined, changed or cancelled by the Restaurant, 24-hour reminder with the manage link.
- Restaurant emails: new, changed and cancelled Bookings (as each Restaurant chooses), every Pending Booking with a reminder before it is declined automatically, and the morning summary.

**Demo:** every email of a Booking's life arrives from the pilot domain, in two languages.

### M6: Staff app ✅

React app (Vite) built with `packages/ui`, for Managers, Staff and Paired Devices, in the staff languages. The minimal part needed for the pilot cut is listed in [Pilot cut](#pilot-cut); the rest follows it.

- Restaurant switcher; day view per Seating with Bookings, Tables and notes.
- Create a Booking (phone or walk-in), move it to other Tables, confirm or decline Pending Bookings, mark Arrived or No-show, cancel a whole Seating.
- Guest records with visit history and No-shows.
- Settings for Managers (everything from M1), Memberships, Paired Devices, Audit Log.

Done so far: the Staff API for service (6a): the day's Seatings, Tables and Bookings; phone Bookings and walk-ins; moving Tables; changing, confirming, declining and cancelling; Arrived and No-show; cancelling a Seating. A test walks every Restaurant endpoint in the OpenAPI document and checks none opens without a login or for another Restaurant.

The Staff app (6b) is served at `/`: a person logs in, or a tablet is paired with a code (`tablr-server pair <restaurant> <name>` for now); a Restaurant switcher for people in several; the day view per Seating with covers, Tables, status, channel, phone and note, read again every 30 seconds.

The booking actions (6c): a Booking by phone and a walk-in seated now; tapping a Booking to accept or decline it, mark Arrived or No-show, move it to other Tables (free ones only, enough seats), change it, or cancel it after asking; a party too large for any Table is accepted at the Tables Staff choose.

For service on a tablet (6d): cancelling a whole Seating, a count of the Bookings to accept, a "New" mark on Bookings that arrive while the day is shown, free Tables per Seating, the screen kept on, installable on the home screen, and back to the start screen when the tablet is unpaired. The pilot cut of M6 is done; Guest records and the Manager screens follow.

Guest records (6e): Staff find a Guest by name, email or phone number; a Guest's record shows their Visits, No-shows, their own cancellations and every Booking, with Staff's note about them, which Staff may correct; each Booking in the day view shows its Guest's note and track record.

Closures (6f): Staff close a Seating from the day view once its Bookings are cancelled, close a run of days ahead (holidays), see the closures to come and reopen them, from a phone or the tablet.

Settings (6g): Managers open Settings from the day view: booking rules, and the Weekly Schedule day by day (Seating names in each of the Restaurant's languages). Changes are Sensitive Actions: without a recent confirmation the forms ask for one first; a change refused because it lapsed meanwhile is kept and offered again on return.

Layout and Profile (6h): Managers add Areas and Tables, change a Table's Party Sizes, join Tables into Table Combinations and remove them, and edit the Restaurant Profile (cuisines, features, price range, own texts per language, address and map coordinates, contact, Directory listing, the Guest-facing notes and cancellation policy).

Team, tablets, emails and activity (6i): Managers invite Managers and Staff, change roles and remove them; pair a tablet by giving it a name and reading out the code, and remove a tablet's access; choose which emails the Restaurant gets and where (D45); and read the Audit Log, fifty entries at a time, with who did what in words.

**Demo:** a full evening of service simulated on a tablet: `tablr-server evening [date]` fills the demo Restaurant's dinner (online, by phone, an AI Assistant, a party of 10 to accept, notes), then the tablet runs it.

### M7: AI Assistants and Directory ✅ (except edge rate limiting, which waits for hosting)

- Directory search in the public API: by name, city, cuisine, price range and features, over Restaurants that haven't opted out.
- Bookings from the public API are Unverified until the Guest confirms by email.
- Published API documentation written for AI Assistants and developers, linked from every Restaurant's website.

Already there from M4 and M5: Bookings through the public API without the widget's bot check are the AI Assistant Channel, Unverified until the Guest confirms by email, and the Restaurant's email says so.

Directory search (7a): `GET /api/public/directory` finds listed Restaurants by part of their name, city, cuisine, price range and features, or near a point within a distance (nearest first), case and accents ignored; each result carries its Booking Link and its API address.

Documentation for AI Assistants (7b): a guide at `/llms.txt` (find, check availability, book or hand over the Booking Link, the etiquette, the error codes), the public endpoints alone as `/api/public/openapi.json`, and on every Restaurant's website the schema.org ReserveAction's second target (the API's booking endpoint, with the guide as its `url`) plus `<TablrHead>` for the page's `<head>` (`service-desc` and `service-doc` links). A test keeps the guide's endpoints in the public API.

**Demo:** an AI Assistant finds the pilot Restaurant by name and city and books it; the Guest confirms by email.

### M8: Privacy, operations and pilot

- **Privacy:** Guests anonymised after 24 months without a Booking (configurable), Booking notes erased 30 days after the visit, "delete this Guest", Audit Log kept 12 months; a data processing agreement for the hosting contract.

Done so far:

- **8a, privacy:** an hourly sweep erases Booking notes and their private links 30 days after the visit, anonymises Guests 24 months after their last Booking (per Restaurant, 6 to 120 months), forgets sent emails after 30 days and Audit Log entries after 12 months. A Manager deletes a Guest at their request from the Guest record, a Sensitive Action refused while the Guest has Bookings to come. The data processing agreement waits for the hosting contract.
- **8b, breach procedure:** [one page](../operations/breach-procedure.md) (contain, assess, tell each affected Restaurant within 24 hours so it can notify the APD/GBA within 72, record) and an empty [breach register](../operations/breaches.md). Renovate's config has been in the repository since M0; the Renovate GitHub App still needs installing on the repository.
- **Operations:** continuous encrypted backups to another EU provider with object lock, weekly automatic restore test, uptime checks and alerts (errors, failed logins, rate-limit spikes, restore failures, new Agency devices), unattended security updates, Renovate installed, and the one-page breach procedure.
- **Pilot:** the pilot Restaurant (live since the pilot cut) runs a week of service on the complete phase 1, including AI Assistant Bookings; fix what it finds.

**Done:** the definition at the top of this plan.

## Data model sketch

```text
restaurants ─┬─ areas ── tables ── table_combination_members ── table_combinations
             ├─ weekly_seatings            (day of week, start, end, name per language)
             ├─ schedule_exceptions ── exception_seatings
             ├─ restaurant_profiles
             ├─ guests ── bookings ── booking_holds   (table, hold_period tstzrange, active;
             │                                         EXCLUDE (table WITH =, hold_period WITH &&) WHERE active)
             ├─ memberships ── people              (people are identified by Rauthy)
             ├─ paired_devices
             └─ audit_log
sessions, outbox                                    (platform tables)
```

Every table holding Restaurant data carries `restaurant_id` and a Row-Level Security policy.

## After phase 1

Phase 1 fits Restaurants with one sitting per lunch or dinner. What comes next, ranked by value to our client Restaurants:

| #   | Next                         | Why                                                                   | Already prepared                                                   |
| --- | ---------------------------- | --------------------------------------------------------------------- | ------------------------------------------------------------------ |
| 1   | Menu (phase 2)               | Feeds the website, the Directory and AI answers from one place        | The Restaurant Profile is the single source (ADR 0002)             |
| 2   | Variable Hold Periods        | Opens Tablr to Restaurants that turn Tables several times per Seating | Holds are time ranges; only a new hold rule per Seating (ADR 0001) |
| 3   | Card guarantees and deposits | For Restaurants where No-shows are costly                             | No-shows are already recorded per Guest                            |
| 4   | Reserve with Google          | Likely the largest outside source of Bookings                         | A new Channel on the public API                                    |
| 5   | Waitlist                     | For Restaurants that are often full                                   | Freed Tables already return to sale                                |
| 6   | SMS reminders                | Read far more than email; a paid extra                                | Notifications go through one outbox                                |

Further out, not planned: other outside Channels (TheFork), an MCP server, Restaurant groups and shared Guests (needs a consent model, ADR 0003), live service tracking and floor plans, staff PINs, push notifications, WhatsApp, voice agents, POS integration.

## Decisions

Settled for phase 1:

| Decision        | Choice                                                                                                                                                                    |
| --------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Market          | Belgium: GDPR, `Europe/Brussels` by default, `fr-BE` formats                                                                                                              |
| First languages | French and English, for Guests and Staff; Dutch is the likely next one                                                                                                    |
| Secrets         | SOPS with age keys, encrypted in the repository; no secret manager service                                                                                                |
| Domain          | A dedicated product domain on Cloudflare, separate from the agency's, with `api.`, `app.`, `auth.`, `admin.` and `cdn.`; `auth.` never changes (passkeys are bound to it) |
| Logins          | Rauthy (Docker, Postgres); passkey required for the Agency, password or passkey for Managers and Staff (ADR 0006)                                                         |

Still open:

| Decision               | Needed by                           |
| ---------------------- | ----------------------------------- |
| The domain name itself | M0 (production skeleton)            |
| Licence for the code   | Before anything is published        |
| Pilot Restaurant       | Pilot cut, ideally chosen during M1 |

## Decisions to review

Taken by Claude while building Phase 1 on its own (agreed on 2026-12-05); each can be reversed at a milestone checkpoint.

- **D1 (M2, changes):** a changed Booking keeps its Tables when it stays in the same Seating and they still seat the party (in the Requested Area, if any); otherwise it gets the smallest fit again.
- **D2 (M2, changes):** an Unverified Booking cannot be changed until the Guest confirms it by email.
- **D3 (M2, changes), revised with the user:** a Guest cannot change a Confirmed Booking into one that would be Pending (Approval Threshold, or too large for any Table): the change is refused with "please contact the Restaurant" and the Booking stays as it was, since a decline would lose it. Staff can make the change. A Booking already Pending may still be changed. A "change request" kept beside the Confirmed Booking may come after Phase 1 if pilots ask for it.
- **D4 (M2, changes):** when only the date changes, the wall-clock arrival time is kept (19:30 on Friday becomes 19:30 on Saturday).
- **D5 (M2, setup):** a setup change is checked after it is made, inside its transaction: every upcoming Booking (active, no outcome, Seating not yet ended) must still find its Seating with the same start and end, and its Tables not removed and still seating the party; otherwise the change is refused with the list and rolled back. Renaming a Seating or moving its Last Arrival is allowed.
- **D6 (M2, setup):** Tables and Table Combinations are removed, not deleted, so past Bookings keep their record; a removed name can be used again. Removing a Table removes the Combinations it is in.
- **D7 (M2, setup):** restaurant setup reads Bookings only through the `upcoming_bookings` view (`security_invoker`), not the bookings tables; the isolation guard now also reports views that would read past Restaurant isolation.
- **D8 (M2, setup):** Staff cancel a whole Seating with one action (`cancel_seating`), which returns the cancelled Bookings so M5 can tell their Guests in one message each. Removing Areas is left for M6, when the staff app needs it.
- **D9 (M3, Memberships):** Managers (and the Agency) invite people as Managers or Staff, change their role and remove them; only Managers see the list of Members and the Audit Log. A Restaurant always keeps at least one Manager.
- **D10 (M3, people):** a person exists once in Tablr, by email; a Restaurant inviting someone already known cannot change their name or language. Inside a Restaurant, only its own Members are visible.
- **D11 (M3, Agency):** the Agency acts inside a Restaurant with a Manager's rights, and the Audit Log shows it as "Agency".
- **D12 (M3, Audit Log):** entries can only be added, never changed or removed by Tablr. They keep the person's id after the person leaves the Restaurant, but no longer show their name. Entries never hold Guest contact details.
- **D13 (M3, logins):** only people Tablr knows can log in: the Agency and invited Members. The first login links the Rauthy account by its verified email, and later logins by Rauthy's id. Someone with no Restaurant left cannot log in.
- **D14 (M3, sessions):** a Member's session lasts 30 days from its last use; an Agency session lasts 12 hours from login, used or not. Logging out ends Tablr's session only, not Rauthy's, so the next login may skip the password unless the person has a passkey.
- **D15 (M3, Sensitive Actions):** a confirmation at Rauthy counts for 10 minutes. It must come from the same person, authenticated after the confirmation started, and from the Agency only with a passkey.
- **D16 (M3, Audit Log):** each login goes into the Audit Log of every Restaurant the person works at. Agency logins go to the server log, since they belong to no Restaurant.
- **D17 (M3, dependencies):** logins use the `openidconnect` crate, as in the Rauthy test. Two advisories it brings are ignored in `deny.toml`, each with its reason. RUSTSEC-2023-0071 (`rsa`, Marvin attack) only concerns RSA private-key operations, and Tablr only verifies public signatures. RUSTSEC-2026-0543 says `chrono` is unmaintained but reports no vulnerability. To revisit when `openidconnect` moves off either crate.
- **D18 (M3, Sensitive Actions):** every change only a Manager may make is a Sensitive Action: Areas, Tables, Table Combinations, the Weekly Schedule, booking rules, the Profile and Memberships. Schedule Exceptions and Bookings are everyday Staff work and are not. The domain functions themselves refuse an unconfirmed Actor, so no endpoint can skip the check.
- **D19 (M3, Audit Log):** these go into the Audit Log: every setup change (including Staff's Schedule Exceptions), every Membership change, every login, each whole Seating cancelled, and everything the Agency does to Bookings. Staff's everyday Booking work does not; the Booking itself records it.
- **D20 (M3, Paired Devices):** a Manager pairs a device with an 8-character code, single-use and valid 10 minutes (starting the pairing is a Sensitive Action). The device keeps its own long-lived cookie and stays paired until revoked, which takes effect at once, or until unused for 90 days. It acts with Staff rights only, so it can never make a Sensitive Action.
- **D21 (M3, privacy):** a person or device asking about a Restaurant they don't belong to gets the same "not found" as for a Restaurant that doesn't exist, so nobody learns which Restaurants use Tablr.
- **D22 (M3, accounts):** inviting someone creates their Rauthy account through its admin API (key rights: create and read users only), in their language and the Brussels time zone, so Rauthy emails them a link to choose a password. Tablr stores Rauthy's id right away, because Rauthy marks the email unverified until then. Someone who already has an account (another Restaurant) keeps it and gets no Rauthy email; Tablr's own "you've been added" email comes with M5.
- **D23 (M3, development):** `just auth` runs Rauthy 0.38 and Mailcrab locally. Every secret (admin password, API key, encryption key) is generated on first start into the git-ignored `dev/rauthy/local/`; none is committed. Production Rauthy waits for hosting.
- **D24 (M3, CSRF):** besides `SameSite=Lax` cookies, Tablr refuses any change (POST, PATCH, DELETE…) a browser sends from another site: a foreign `Origin` or `Sec-Fetch-Site: cross-site`. Requests without browser headers, such as curl, pass.
- **D25 (M3, invitations):** a Membership is created even if Rauthy cannot be reached; the answer says `not_created` and the Agency makes the login later. Inviting a current Member again is refused.
- **D26 (M4, channels):** a public Booking sent with a valid Turnstile token comes from the Booking Widget; one without comes from an AI Assistant and is Unverified until the Guest confirms it by email. A failed or reused Turnstile token is refused, not quietly counted as an AI Assistant's.
- **D27 (M4, Manage Link):** a random token whose SHA-256 alone is stored; the browser sends it as `Authorization: Bearer`, and the link carries it after `#`, so it never reaches server logs. The Booking Widget gets it at once; an AI Assistant never does: the Guest receives it by email (M5), so only the Guest can confirm an Unverified Booking.
- **D28 (M4, public API):** any website may call `/api/public/…` (CORS `*`), and the cross-site check of D24 does not apply there: it uses no cookies. Restaurants are addressed by id.
- **D29 (M4, development):** without keys of its own, `just run` uses Cloudflare's published Turnstile test keys, with which every check passes.
- **D30 (M4, widget):** the Booking Widget is one file, `tablr-booking.js`, defining `<tablr-booking>` with React inside (108 kB gzipped). Switching to Preact would roughly halve it; worth it only if the pilot's site feels slow.
- **D31 (M4, widget):** the calendar offers every day of the Booking Window; a closed day says so once chosen, rather than the widget first fetching which days are open.
- **D32 (M4, widget):** a refused time ("just taken") is cleared and the message shows next to the times, so the Guest picks another without losing what they typed.
- **D33 (M4, Booking Link):** `{Tablr}/book/{restaurant}?date=…&party=…&area=…&lang=…`, served by Tablr itself with the widget; the Manage Link is the same page with `?lang=` and `#manage=<token>`. The page is `noindex` and sends no Referer. The public API's Restaurant answer includes the Booking Link, so AI Assistants can build one.
- **D34 (M4, schema.org):** Tablr builds each Restaurant's JSON-LD (`/api/public/restaurants/{id}/schema.org?lang=`) from its Profile and Weekly Schedule, with Seatings as opening hours and a ReserveAction to the Booking Link. Schedule Exceptions are left out for now.
- **D35 (M4, Booking Link):** the hosted page uses the neutral look until a Restaurant's own look (brand colour, font) is stored with its setup in M6; embedded widgets already take it from their attributes.
- **D36 (M4, site rebuilds):** a Restaurant's deploy hook is kept where Tablr's request role cannot read it. Database triggers mark the site changed when its Profile, Weekly Schedule, name or languages change; the hook is called once changes have been quiet for a minute, and a failed call is retried ten minutes later. The Agency sets the hook with `tablr-server site-hook` until it has pages (M6).
- **D37 (M4, Astro):** `<TablrBooking>` fetches the schema.org data when the site is built, and a failed fetch fails the build: publishing stale opening hours is worse than keeping the previous build.
- **D38 (M4, demo site):** `apps/demo-site` builds only against a running Tablr, so CI does not build it; CI runs the component's tests, which render it with Astro's container.
- **D39 (M5, sending):** emails go out over SMTP: Mailcrab locally, Brevo's SMTP relay in production (`TABLR_SMTP_URL`, `TABLR_MAIL_FROM`). Until a Restaurant's own domain is verified with Brevo, its emails come from Tablr's address under the Restaurant's name, and replies go to the Restaurant's email from its Profile.
- **D40 (M5, Staff Bookings):** a Booking Staff make with the Guest's email address gets the same confirmation and Manage Link as an online one. A Booking recorded once its arrival time has passed (a walk-in) emails nobody.
- **D41 (M5, recipient):** emails about a Booking go to the name and address given for that Booking, even when its phone number ties it to a Guest known by another address.
- **D42 (M5, failures):** an email the mail server refuses is tried again after 1, 5 and 15 minutes, 1 hour and 4 hours, then given up. Once sent or given up, an email's text (which holds the Manage Link) is deleted; who it went to and when stays.
- **D43 (M5, receipts):** Guests also get an email when they change or cancel a Booking themselves, not only when the Restaurant does: a written record of what they did. A Booking that is over (declined, cancelled, lapsed) offers to book another date instead of the Manage Link.
- **D44 (M5, reminders):** a Confirmed Booking is reminded 24 hours ahead, once for its arrival time (again if it moves). A Booking made within 36 hours of arriving gets no reminder: its confirmation is recent enough.
- **D45 (M5, Restaurant emails):** they go to the Restaurant Profile's email unless a Manager sets another; new Bookings, changes, cancellations and the morning summary are on until turned off, while requests to accept always go out. Only what Guests (or Tablr) did is emailed: Staff know what they did. Replies go to the Guest. Changing where they go is a Sensitive Action, in the Audit Log. The Staff app shows these choices from M6; until then the emails' button opens Tablr's home.
- **D46 (M5, request reminder):** a request still unanswered an hour before Tablr declines it is recalled to the Restaurant once, if it had at least two hours in all.
- **D47 (M5, morning summary):** sent once a day between 08:00 and 11:00 Restaurant time, listing the day's Confirmed and Pending Bookings by Seating with their notes; nothing on a day without Bookings.
- **D48 (M6, moving Tables):** Staff may move a Booking to any free Tables that together seat the party, including for a Booking already seated; the Guest is not emailed, since where they sit is the Restaurant's business. The day view shows each Booking's Guest as the Restaurant knows them.
- **D49 (M6, Staff app):** the Staff app speaks French and English for now (the person's language, or the tablet's); Dutch and German follow with the Guest-facing words' translations. A tablet remembers its Restaurant in the browser, and the day it shows is the tablet's own date. The Agency pairs the pilot's tablet from the command line until the Manager screens (later in M6) let a Manager do it.
- **D50 (M6, actions on a Booking):** Arrived and No-show are offered once the Seating has started; a walk-in is offered on today only, arriving now; cancelling asks once more and says the Guest is emailed when they have an address. A Booking taken by phone gets the Restaurant's first language for its emails until the form offers a choice.
- **D51 (M6, who is coming):** each Booking keeps the name, phone and email given for it, and Staff see those, not the matched Guest record's: a phone number shared with a Guest Tablr knows under another name showed that other name. Merging or telling apart such Guests waits for Guest records.
- **D52 (M6, during service):** "New" marks Bookings that appear while the day is shown, except in the read that follows a change made on that tablet, until opened. Cancelling a Seating does not close it to new Bookings; closing stays a Manager setting.
- **D53 (M6, Guest records):** Staff and Paired Devices see and correct Guest records and notes (not a Sensitive Action; exporting and deleting Guests are, in M8); the Audit Log records which fields changed, not their values. A Guest's cancellations count only those they made themselves. The English Staff app says "people" for the sum of Party Sizes (the glossary avoids "covers"); the French keeps the trade's "couverts".
- **D54 (M6, closures):** Closing a Seating or days is open to Staff and Paired Devices, as Schedule Exceptions already were (M1): it is how a service is called off on the night. Closing a single Seating writes a one-day Exception keeping the day's other Seatings; a day inside a longer Exception is changed there instead. Closing waits until the Bookings are cancelled (cancelling tells the Guests); it never cancels them itself.
- **D55 (M6, Manager settings):** Settings live in the Staff app for Managers and the Agency (not Staff, not Paired Devices, which may still read the rules and Weekly Schedule). Confirmation is asked up front when it is not recent, rather than at the first save; a lapsed confirmation keeps the unsaved change in the browser session (not on the server) and restores it on return. The Weekly Schedule is edited one day at a time, as the setup library already replaces a day's Seatings whole. Remaining settings follow: Layout and Profile (6h), Memberships, Paired Devices and the Audit Log (6i).
- **D56 (M6, Layout and Profile settings):** Each Layout change saves at once (as the setup library makes them one by one, each guarded against upcoming Bookings); the Profile is saved as a whole. Areas and Tables cannot be renamed or reordered from the app yet, as the library has no such change; a Table Combination is named after its Tables ("T1+T2"). Map coordinates are typed in, as copied from a map pin (Q73); there is no map picker. Cuisine and feature labels come from the server in the person's language.
- **D57 (M6, team, tablets, emails, activity):** All four live under Settings for Managers and the Agency. Inviting, changing roles, removing, pairing and revoking, and changing where emails go are Sensitive Actions (as in M2 and D45); reading the Audit Log is not. The Audit Log names a tablet by the name it was paired with, and a person who has left the Restaurant as "former member". Audit details (which fields changed) are not shown yet: only who, what and when.
- **D58 (M7, Directory search):** The Directory reads across Restaurants as a privileged job, and only Profile fields a Restaurant publishes; Restaurants that opted out are never found, and the demo Restaurant stays out. A Restaurant without a Profile yet is listed (Q72's "listed unless they opt out"). Names match on any part, cities whole, both without case or accents, compared in the server rather than with a Postgres extension the host may lack; phase 1 has few Restaurants, so the database narrows by cuisine, price and features and the rest is filtered in memory (revisit past a few hundred Restaurants). At most 20 results; "near" defaults to 10 km. Cuisine and feature labels come in the language asked for, English by default.
- **D59 (M7, documentation for AI Assistants):** The guide is plain Markdown at `/llms.txt`, the place assistants look, with the server's address filled in; it asks assistants to book only at the Guest's request and with the Guest's own details, and to tell them to confirm by email. The public OpenAPI document lists only `/api/public/` endpoints and any site may read it. Restaurant websites point to both twice: in the schema.org data they already embed (no change needed on the sites) and, where the site adds `<TablrHead>`, as `<link>`s. An MCP server stays out, as ADR 0002 decided.
- **D60 (M8, privacy):** Anonymising keeps a Guest's Bookings (counts, history, table use) but clears every name, contact detail, note and private link on them; an Anonymised Guest leaves the Guest list and cannot be edited back. "Delete this Guest" waits until the Guest's upcoming Bookings are cancelled, so no Booking loses its contact. Sent emails are forgotten after 30 days (Tablr needs them only to avoid sending twice). The sweep runs hourly and is safe to repeat. The retention period is per Restaurant (default 24 months) but has no screen yet: the Agency sets it on request.
