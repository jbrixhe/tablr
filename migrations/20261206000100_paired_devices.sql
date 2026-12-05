-- Paired Devices: shared tablets a Manager links to the Restaurant, acting
-- with Staff rights without a personal login (ADR 0006).

-- A pairing a Manager started; the device has 10 minutes to enter the code.
CREATE TABLE device_pairings (
    -- SHA-256 of the code shown to the Manager.
    code_hash bytea PRIMARY KEY,
    restaurant_id uuid NOT NULL REFERENCES restaurants (id),
    name text NOT NULL CHECK (name <> ''),
    started_by uuid NOT NULL,
    expires_at timestamptz NOT NULL
);
SELECT isolate_by_restaurant('device_pairings');

CREATE TABLE paired_devices (
    id uuid PRIMARY KEY,
    restaurant_id uuid NOT NULL REFERENCES restaurants (id),
    name text NOT NULL CHECK (name <> ''),
    -- SHA-256 of the token the device holds.
    token_hash bytea NOT NULL UNIQUE,
    paired_by uuid NOT NULL,
    paired_at timestamptz NOT NULL,
    last_seen_at timestamptz NOT NULL,
    revoked_at timestamptz,
    revoked_by uuid
);
SELECT isolate_by_restaurant('paired_devices');
CREATE INDEX paired_devices_by_restaurant ON paired_devices (restaurant_id, paired_at);
