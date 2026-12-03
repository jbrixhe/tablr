# Modular monolith, not microservices

Tablr is one Rust binary backed by one PostgreSQL database, split internally into modules (one crate per module in a Cargo workspace: bookings and availability, restaurant setup, guests, notifications, public API and Directory, auth) that talk only through defined interfaces. Authentication is middleware that turns a session into an Actor (who, which Restaurant, which role) that every module receives. We chose this over microservices because the core guarantee, that a Table is never double-booked, relies on a single database transaction and constraint; splitting it across services would make it a distributed problem and multiply deployment, monitoring and auth work for one developer on one server.

## Consequences

- A module (likely notifications first) can be split out later; a gateway would then validate the session cookie and pass a short-lived signed token to internal services, so the browser side doesn't change.
