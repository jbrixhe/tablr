# Public API and Booking Link for AI Assistants, not an MCP server

AI Assistants are a first-class Channel from phase 1. We expose them through a public, documented HTTP API (OpenAPI) and a pre-filled Booking Link per Restaurant, rather than an MCP server. Few Guests will install an MCP connector themselves, whereas every assistant can hand a Guest a Booking Link today, and browser-driving agents can use the Booking Widget. The same API serves our own React apps, so it costs nothing extra; an MCP server can be added later as a thin wrapper over the OpenAPI spec once assistants discover connectors automatically.

Tablr is the single source of truth for each Restaurant Profile (cuisine, price range, features, descriptions), which feeds both the Directory exposed through the API and the schema.org data that our Astro websites generate at build time (rebuilt by webhook when the Profile or schedule changes). Guests never see a Tablr brand: being searchable by AI does not make Tablr a consumer platform.

## Consequences

- Bookings made through the public API count as the AI Assistant Channel and only hold their Tables until the Guest confirms by email (Unverified Booking).
- Rate limiting at the Cloudflare edge is the first line of defence for the public API.
