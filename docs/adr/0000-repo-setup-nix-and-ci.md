# Repo setup: one repo, a Nix flake for the toolchain, CI inside the same shell

Tablr lives in a single repository holding a Cargo workspace (`crates/`, one crate per module) and a pnpm workspace (`apps/`, `packages/`) side by side. A Nix flake is the single source of the toolchain: its dev shell provides Rust (pinned in `rust-toolchain.toml`, through `rust-overlay`), Node, pnpm, PostgreSQL, `sqlx-cli`, `cargo-nextest`, `cargo-deny`, `just` and the formatters, and direnv loads it when entering the repo. `just` recipes are the only way commands are run, by people, CI and agents alike. GitHub Actions runs every check inside that same dev shell (Determinate Nix and Magic Nix Cache), including Rust tests against a real PostgreSQL, because our two key guarantees (no double booking, Restaurant isolation) are enforced by the database. We chose Nix over per-tool installers (rustup, nvm, Homebrew, Docker dev containers) so that a laptop, CI and later the server all use exactly the same versions; the cost is that contributors need Nix installed.

## Consequences

- `nix flake check` verifies formatting (`treefmt`: rustfmt, prettier, nixfmt, taplo); `just check` runs everything CI runs.
- Renovate updates Cargo, pnpm, GitHub Actions and `flake.lock`; it must be enabled as a GitHub App on the repository.
- Deployment to the OVH server is decided separately.
