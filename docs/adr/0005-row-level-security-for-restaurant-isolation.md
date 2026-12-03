# Row-Level Security to isolate Restaurants

All Restaurants share one database. Besides filtering by Restaurant in application code, every table holding Restaurant data has a PostgreSQL Row-Level Security policy restricting rows to the current Restaurant, which the API sets at the start of each request's transaction from the Actor. A forgotten filter then returns nothing instead of leaking another Restaurant's Guests. We chose this over a database or schema per Restaurant, which isolates more strongly but makes migrations, the Directory and the Agency's cross-Restaurant views much harder for dozens of small tenants.

## Consequences

- The Agency and background jobs (reminders, anonymisation, the Directory) use a separate, explicitly privileged database path, and their actions in a Restaurant are written to its Audit Log.
- A test suite tries to read and change another Restaurant's data through every API endpoint.
