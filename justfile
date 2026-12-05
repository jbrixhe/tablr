# Run `just` to list recipes. Everything runs inside the Nix dev shell (`direnv allow` or `nix develop`).

default:
    @just --list

# Start the local PostgreSQL (data in .data/postgres, socket only, no TCP port)
db:
    #!/usr/bin/env bash
    set -euo pipefail
    if [ ! -d "$PGDATA" ]; then
        initdb --auth=trust --no-locale --encoding=UTF8 -U postgres "$PGDATA" > /dev/null
    fi
    if ! pg_ctl status > /dev/null 2>&1; then
        pg_ctl start -l "$PGDATA/server.log" -o "-k $PGDATA -c listen_addresses=''" > /dev/null
    fi
    psql -U postgres -d postgres -tc "SELECT 1 FROM pg_database WHERE datname = 'tablr'" | grep -q 1 \
        || createdb -U postgres tablr
    echo "PostgreSQL running, DATABASE_URL=$DATABASE_URL"

# Stop the local PostgreSQL
db-stop:
    pg_ctl stop

# Run the API server (http://127.0.0.1:8000/health), with logins if `just auth` ran
run:
    #!/usr/bin/env bash
    set -euo pipefail
    if [ -f dev/rauthy/local/tablr.env ]; then set -a; . dev/rauthy/local/tablr.env; set +a; fi
    # Cloudflare's published Turnstile test keys: every check passes.
    export TABLR_TURNSTILE_SITE_KEY="${TABLR_TURNSTILE_SITE_KEY:-1x00000000000000000000AA}"
    export TABLR_TURNSTILE_SECRET="${TABLR_TURNSTILE_SECRET:-1x0000000000000000000000000000000AA}"
    # Emails go to Mailcrab (http://localhost:1080), which `just auth` starts.
    export TABLR_SMTP_URL="${TABLR_SMTP_URL:-smtp://localhost:1025}"
    export TABLR_MAIL_FROM="${TABLR_MAIL_FROM:-reservations@tablr.test}"
    # The server hosts the Booking Widget (/widget/, /book/…) and the Staff
    # app (/): build them fresh.
    (cd apps/widget && pnpm -s build > /dev/null)
    (cd apps/staff && pnpm -s build > /dev/null)
    cargo run -p tablr-server

# The Booking Widget's development page (http://localhost:5173), against `just run`
widget:
    cd apps/widget && pnpm dev

# The Staff app with hot reload (http://localhost:5173), against `just run`
staff:
    cd apps/staff && pnpm dev

# A Restaurant's Astro website with the widget (http://localhost:4321), against `just run`
demo-site:
    #!/usr/bin/env bash
    set -euo pipefail
    export TABLR_SERVER="${TABLR_SERVER:-http://localhost:8000}"
    export TABLR_RESTAURANT="${TABLR_RESTAURANT:-$(cargo run -q -p tablr-server -- seed | grep -oE '[0-9a-f]{8}-[0-9a-f-]{27}')}"
    cd apps/demo-site && pnpm dev

# Start Rauthy for logins (http://localhost:8080/auth/v1/) and Mailcrab for its emails (http://localhost:1080)
auth:
    dev/rauthy/setup.sh
    docker compose -f dev/rauthy/compose.yaml up -d --wait

# Stop Rauthy and Mailcrab (their data stays)
auth-stop:
    docker compose -f dev/rauthy/compose.yaml down

# Print the local Agency admin login for Rauthy
auth-admin:
    @echo "agency@tablr.test / $(sed -n 's/^password_plain = "\(.*\)"/\1/p' dev/rauthy/local/config.toml)"

# Create the pilot-like demo Restaurant (idempotent)
seed:
    cargo run -p tablr-server -- seed

# Make someone an Agency person, e.g. just agency agency@tablr.test "Agence"
agency email name:
    #!/usr/bin/env bash
    set -euo pipefail
    if [ -f dev/rauthy/local/tablr.env ]; then set -a; . dev/rauthy/local/tablr.env; set +a; fi
    cargo run -q -p tablr-server -- agency "{{email}}" "{{name}}"

# Invite someone, e.g. just invite "Restaurant Démo" marie@chezmarie.test Marie manager
invite restaurant email name role language="fr":
    #!/usr/bin/env bash
    set -euo pipefail
    if [ -f dev/rauthy/local/tablr.env ]; then set -a; . dev/rauthy/local/tablr.env; set +a; fi
    cargo run -q -p tablr-server -- invite "{{restaurant}}" "{{email}}" "{{name}}" "{{role}}" "{{language}}"

# Book, change and cancel against the demo Restaurant (the M2 demo)
demo:
    cargo run -q -p tablr-server -- demo

# Format every file (Rust, Nix, TOML, JS/TS, Markdown, YAML)
fmt:
    treefmt

# Fail if any file is not formatted
fmt-check:
    treefmt --ci

# Clippy with warnings as errors
lint:
    cargo clippy --workspace --all-targets --locked -- -D warnings

# Rust tests (needs `just db` for database tests)
test:
    cargo nextest run --workspace --locked --no-tests=pass

# Known vulnerabilities, licences and sources of Rust dependencies
deny:
    cargo deny check

# Compile-time checked queries are up to date (once the first sqlx query exists)
sqlx-check:
    #!/usr/bin/env bash
    set -euo pipefail
    if [ -d .sqlx ]; then cargo sqlx prepare --workspace --check; else echo "no .sqlx yet, skipping"; fi

# Frontend workspaces: install, lint, typecheck, test, build
js:
    pnpm install --frozen-lockfile
    pnpm run lint
    pnpm run typecheck
    pnpm run test
    pnpm run build

# Everything CI runs
check: fmt-check lint test deny sqlx-check js
