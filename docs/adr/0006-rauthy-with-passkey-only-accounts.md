# Rauthy as identity server, with passkey-only accounts

Logins for the Agency, Managers and Staff are handled by a self-hosted Rauthy (a Rust OpenID Connect provider) on our server, using its Postgres backend. Every account is passkey-only: people join through an invitation email in which they register a passkey, and a lost passkey is replaced through a reset email that the Agency triggers. There are no passwords and no email-link logins. We preferred a self-hosted server to building login ourselves or using a hosted provider (no extra processor holding personal data, no per-user pricing, no passkeys tied to a vendor's domain), and Rauthy over Kanidm, Ory Kratos, Zitadel and Keycloak because it is Rust, light, Postgres-backed, independently audited and passkey-first. None of the Rust options support email-link login, so we chose passkeys for everyone over reintroducing passwords.

Tablr talks to Rauthy only through standard OIDC and keeps its own server-side sessions, so Rauthy is only involved at login and when a Sensitive Action needs a fresh confirmation. Memberships, roles, Paired Devices, the Audit Log and Row-Level Security stay in Tablr. Replacing Rauthy later (it is pre-1.0 and mostly maintained by one person) is therefore mainly configuration, at the cost of everyone registering new passkeys.

## Consequences

- Paired Devices are not Rauthy users: Tablr issues their long-lived sessions itself after a Manager pairs the device.
- Passkeys are bound to the domain Rauthy is served from (`auth.` on our product domain), so that domain must never change: moving it means every person registers new passkeys.
- The Agency keeps a second passkey on a hardware key stored offline, with direct admin access to Rauthy on the server as the last resort.
- Before building, a short spike must confirm: passkey-only login against Tablr, branding and translation of the login page in our staff languages, forcing passkey-only for every account, the reset flow, and Rauthy on our Postgres behind the Cloudflare Tunnel.
