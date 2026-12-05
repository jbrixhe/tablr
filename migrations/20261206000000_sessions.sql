-- Logins (ADR 0006): attempts on their way through Rauthy, and Tablr's own
-- sessions. Neither belongs to a Restaurant: only the privileged path reads
-- them, never a Restaurant's transactions.

-- A login (or Sensitive Action confirmation) sent to Rauthy and not back yet.
CREATE TABLE login_attempts (
    -- SHA-256 of the OAuth `state`, which only the browser holds.
    state_hash bytea PRIMARY KEY,
    pkce_verifier text NOT NULL,
    nonce text NOT NULL,
    purpose text NOT NULL CHECK (purpose IN ('login', 'confirm')),
    -- Where to go afterwards: a path on Tablr, never another site.
    return_to text NOT NULL CHECK (return_to ~ '^/([^/\\]|$)'),
    -- For a confirmation, the session being confirmed.
    session_id uuid,
    created_at timestamptz NOT NULL,
    expires_at timestamptz NOT NULL
);

CREATE TABLE sessions (
    id uuid PRIMARY KEY,
    -- SHA-256 of the cookie's token, which only the browser holds.
    token_hash bytea NOT NULL UNIQUE,
    person_id uuid NOT NULL REFERENCES people (id) ON DELETE CASCADE,
    created_at timestamptz NOT NULL,
    last_seen_at timestamptz NOT NULL,
    expires_at timestamptz NOT NULL,
    -- When the person last proved who they are at Rauthy (`auth_time`), and
    -- whether with a passkey (`amr` holds `mfa`).
    confirmed_at timestamptz NOT NULL,
    passkey boolean NOT NULL
);
CREATE INDEX sessions_by_person ON sessions (person_id);
CREATE INDEX sessions_by_expiry ON sessions (expires_at);

REVOKE ALL ON login_attempts, sessions FROM tablr_app;
