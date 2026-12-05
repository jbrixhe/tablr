#!/usr/bin/env bash
# Generates local Rauthy secrets once, into dev/rauthy/local/ (git-ignored),
# and the matching Tablr settings into dev/rauthy/local/tablr.env.
set -euo pipefail
cd "$(dirname "$0")"
[ -f local/config.toml ] && exit 0

mkdir -p local/bootstrap
# Letters and digits only (Rauthy wants alphanumeric secrets); finite input,
# so no SIGPIPE under pipefail.
alnum() { openssl rand -base64 192 | LC_ALL=C tr -dc 'A-Za-z0-9' | cut -c1-"$1"; }
admin_password="Dev-$(alnum 20)-1"
api_secret="$(alnum 64)"
pg_password="$(alnum 32)"

sed -e "s|@ADMIN_PASSWORD@|$admin_password|" \
    -e "s|@RAFT_SECRET@|$(alnum 48)|" \
    -e "s|@CLUSTER_API_SECRET@|$(alnum 48)|" \
    -e "s|@PG_PASSWORD@|$pg_password|" \
    -e "s|@ENCRYPTION_KEY@|$(openssl rand -base64 32)|" \
    config.template.toml >local/config.toml
cp bootstrap/clients.json local/bootstrap/clients.json
# Tablr's key: create and read users, nothing else. Bootstrapped once, on
# Rauthy's first start with an empty database.
cat >local/bootstrap/api_keys.json <<JSON
[
  {
    "name": "tablr",
    "secret": { "Plain": "$api_secret" },
    "access": [{ "group": "Users", "access_rights": ["read", "create"] }]
  }
]
JSON
printf 'POSTGRES_USER=rauthy\nPOSTGRES_PASSWORD=%s\nPOSTGRES_DB=rauthy\n' "$pg_password" >local/postgres.env
cat >local/tablr.env <<ENV
TABLR_OIDC_ISSUER=http://localhost:8080/auth/v1/
TABLR_OIDC_CLIENT_ID=tablr
TABLR_RAUTHY_URL=http://localhost:8080/auth/v1/
# Single quotes: the key holds a \$ that a shell must not expand.
TABLR_RAUTHY_API_KEY='tablr\$$api_secret'
ENV
chmod 600 local/*.env local/config.toml local/bootstrap/api_keys.json
cat <<MSG
Generated dev/rauthy/local/. Agency admin: agency@tablr.test / $admin_password
(also printed by: just auth-admin). It must register a passkey on first login.
MSG
