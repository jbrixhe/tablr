-- Notifications (M5): what happens to a Booking is written, in the same
-- transaction, to booking_events (the outbox); a job turns each event into
-- emails, queued in emails, and sends them. Tablr's request role may only add
-- events and Manage Links: it never reads emails or tokens back.

-- Where to write to the Guest about one Booking: the name and address given
-- for it (the Guest it belongs to may have others), and the Manage Link's
-- token, so later emails carry the same link. bookings keeps only the
-- token's hash, for opening the link.
CREATE TABLE manage_links (
    booking_id uuid PRIMARY KEY,
    restaurant_id uuid NOT NULL REFERENCES restaurants (id),
    token text NOT NULL,
    name text NOT NULL,
    email text,
    FOREIGN KEY (restaurant_id, booking_id) REFERENCES bookings (restaurant_id, id)
);
SELECT isolate_by_restaurant('manage_links');
REVOKE ALL ON manage_links FROM tablr_app;
GRANT INSERT ON manage_links TO tablr_app;

CREATE TABLE booking_events (
    id uuid PRIMARY KEY,
    restaurant_id uuid NOT NULL REFERENCES restaurants (id),
    booking_id uuid NOT NULL,
    kind text NOT NULL CHECK (kind IN (
        'created', 'verified', 'confirmed', 'declined', 'cancelled', 'changed', 'expired')),
    -- Who caused it: the Guest, Staff (or the Agency), or Tablr itself.
    by text NOT NULL CHECK (by IN ('guest', 'staff', 'tablr')),
    -- The Booking's status just after it happened.
    status text NOT NULL,
    created_at timestamptz NOT NULL DEFAULT now(),
    -- When the job turned it into emails.
    handled_at timestamptz,
    FOREIGN KEY (restaurant_id, booking_id) REFERENCES bookings (restaurant_id, id)
);
CREATE INDEX booking_events_unhandled ON booking_events (created_at) WHERE handled_at IS NULL;
SELECT isolate_by_restaurant('booking_events');
REVOKE ALL ON booking_events FROM tablr_app;
GRANT INSERT ON booking_events TO tablr_app;

CREATE TABLE emails (
    id uuid PRIMARY KEY,
    restaurant_id uuid NOT NULL REFERENCES restaurants (id),
    booking_id uuid,
    -- What it is, e.g. guest.confirmation.
    kind text NOT NULL,
    to_address text NOT NULL,
    to_name text,
    from_name text NOT NULL,
    reply_to text,
    subject text NOT NULL,
    -- Cleared once sent: they can hold a Manage Link.
    html text,
    body text,
    created_at timestamptz NOT NULL DEFAULT now(),
    sent_at timestamptz,
    attempts int NOT NULL DEFAULT 0,
    next_attempt_at timestamptz NOT NULL DEFAULT now(),
    -- Set when Tablr stops trying.
    given_up_at timestamptz,
    last_error text,
    FOREIGN KEY (restaurant_id, booking_id) REFERENCES bookings (restaurant_id, id)
);
CREATE INDEX emails_due ON emails (next_attempt_at)
    WHERE sent_at IS NULL AND given_up_at IS NULL;
SELECT isolate_by_restaurant('emails');
REVOKE ALL ON emails FROM tablr_app;
