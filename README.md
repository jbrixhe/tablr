# Tablr

A table booking engine for restaurants: a Rust API and React apps. See [GLOSSARY.md](GLOSSARY.md) for the domain language and [docs/adr](docs/adr) for the decisions behind the design.

## Getting started

You need [Nix](https://nixos.org/download) (with flakes) and, ideally, [direnv](https://direnv.net).

```sh
direnv allow    # or: nix develop
just db         # start a local PostgreSQL (socket only, data in .data/)
just auth       # start Rauthy (logins) and Mailcrab (every email, http://localhost:1080)
just run        # start the API server on http://127.0.0.1:8000
just widget     # the Booking Widget on a test page, http://localhost:5173
just demo-site  # a Restaurant's Astro website with the widget, http://localhost:4321
just seed       # create the pilot-like demo Restaurant (idempotent)
just demo       # book, change and cancel against it (the M2 demo)
just check      # run everything CI runs (tests need `just db`)
```

`just` lists every recipe.

## Layout

```text
crates/     Rust workspace, one crate per module
migrations/ Database migrations (SQLx), applied by the server at startup
apps/       React apps (staff app, booking widget)
packages/   Shared JS packages (UI components, Astro integration)
docs/adr/   Architecture decision records
```
