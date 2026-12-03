# Rauthy as identity server: passkeys for the Agency, password or passkey for Restaurants

Logins for the Agency, Managers and Staff are handled by a self-hosted Rauthy (a Rust OpenID Connect provider), run as its official Docker image on our server with its Postgres backend. Managers and Staff join through an invitation email and choose a password or a passkey, can add a passkey later, and reset a forgotten password themselves by email. Agency accounts must log in with a passkey. We preferred a self-hosted server to building login ourselves or using a hosted provider (no extra processor holding personal data, no per-user pricing, no passkeys tied to a vendor's domain), and Rauthy over Kanidm, Ory Kratos, Zitadel and Keycloak because it is Rust, light, Postgres-backed, independently audited and passkey-first.

We first chose passkey-only accounts for everyone. The spike showed Rauthy has no setting to force that (each person picks at their invitation), and that restaurant staff who lose a passkey would always need the Agency to get back in. We accepted passwords for restaurant accounts, where self-service recovery matters more, and kept passkeys mandatory for the Agency, whose accounts reach every Restaurant. Rauthy's own admin pages already refuse an Agency session without a passkey, but they do not stop a password login to Tablr, so Tablr enforces the rule itself: it rejects an Agency login whose ID token `amr` claim does not contain `mfa`.

Tablr talks to Rauthy only through standard OIDC (authorization code with PKCE) and keeps its own server-side sessions, so Rauthy is only involved at login and when a Sensitive Action needs a fresh confirmation (`prompt=login` with `max_age=0`, checked against `auth_time`). Memberships, roles, Paired Devices, the Audit Log and Row-Level Security stay in Tablr. Replacing Rauthy later (it is pre-1.0 and mostly maintained by one person) is therefore mainly configuration, at the cost of everyone setting up their login again.

## Consequences

- Tablr rejects Agency logins without `amr: mfa`, as its own check; Rauthy alone does not stop them.
- Once a Manager or Staff member adds a passkey, Rauthy asks for it at every login and every password reset, so a stolen mailbox alone cannot take over that account; a lost passkey is deleted by the Agency, after which the password works alone again.
- Tablr creates accounts through Rauthy's API with the person's language and `Europe/Brussels`, sends `ui_locales` and `login_hint` at login, and keeps `password_reset_link_always` on so "Mot de passe oublié ?" is always visible.
- Branding is per client: a logo plus separate light and dark colour themes.
- Paired Devices are not Rauthy users: Tablr issues their long-lived sessions itself after a Manager pairs the device.
- Passkeys are bound to the domain Rauthy is served from (`auth.` on our product domain), so that domain must never change: moving it means every passkey is registered again.
- Agency recovery has three layers: a second passkey on a hardware key stored offline; a break-glass Rauthy API key, sealed with SOPS, that can delete a lost passkey through the API; and, last, SSH through Cloudflare Access to Rauthy's Postgres.
- Running behind the Cloudflare Tunnel (proxy mode, `CF-Connecting-IP`, HTTPS origin) was not part of the spike; the production skeleton checks it.
