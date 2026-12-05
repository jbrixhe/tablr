-- Guests, Bookings and the Tables they hold (ADR 0001).

-- A Restaurant's Guests (Q75): the same email or phone number within a
-- Restaurant means the same Guest. Emails are stored lower-case, phone
-- numbers as +<country code><number>.
CREATE TABLE guests (
    id uuid PRIMARY KEY,
    restaurant_id uuid NOT NULL REFERENCES restaurants (id),
    name text NOT NULL CHECK (btrim(name) <> ''),
    email text CHECK (email = lower(email) AND email LIKE '%_@_%'),
    phone text CHECK (phone ~ '^\+[0-9]{8,15}$'),
    language text,
    created_at timestamptz NOT NULL DEFAULT now(),
    UNIQUE (restaurant_id, id)
);
CREATE UNIQUE INDEX guests_email ON guests (restaurant_id, email) WHERE email IS NOT NULL;
CREATE UNIQUE INDEX guests_phone ON guests (restaurant_id, phone) WHERE phone IS NOT NULL;
SELECT isolate_by_restaurant('guests');

CREATE TABLE bookings (
    id uuid PRIMARY KEY,
    restaurant_id uuid NOT NULL REFERENCES restaurants (id),
    -- None for a walk-in who gave no details.
    guest_id uuid,
    -- The Seating, as booked: its date and when it starts and ends.
    seating_date date NOT NULL,
    seating_starts timestamptz NOT NULL,
    seating_ends timestamptz NOT NULL CHECK (seating_ends > seating_starts),
    arrival_at timestamptz NOT NULL
        CHECK (arrival_at >= seating_starts AND arrival_at < seating_ends),
    party_size int NOT NULL CHECK (party_size >= 1),
    requested_area_id uuid,
    combination_id uuid,
    status text NOT NULL
        CHECK (status IN ('unverified', 'pending', 'confirmed', 'cancelled', 'declined')),
    channel text NOT NULL CHECK (channel IN ('online', 'ai_assistant', 'staff')),
    language text NOT NULL,
    note text,
    -- Unverified: when it lapses; Pending: when it is declined automatically.
    expires_at timestamptz,
    created_at timestamptz NOT NULL DEFAULT now(),
    UNIQUE (restaurant_id, id),
    FOREIGN KEY (restaurant_id, guest_id) REFERENCES guests (restaurant_id, id),
    FOREIGN KEY (restaurant_id, requested_area_id) REFERENCES areas (restaurant_id, id),
    FOREIGN KEY (restaurant_id, combination_id) REFERENCES table_combinations (restaurant_id, id)
);
-- Q76: a Guest booking themselves holds at most one active Booking per
-- Seating; Staff may make more.
CREATE UNIQUE INDEX bookings_one_per_seating
    ON bookings (restaurant_id, guest_id, seating_starts)
    WHERE channel <> 'staff' AND status IN ('unverified', 'pending', 'confirmed');
CREATE INDEX bookings_by_seating ON bookings (restaurant_id, seating_starts);
SELECT isolate_by_restaurant('bookings');

-- Each Table a Booking holds, for its Hold Period. While active, no two
-- holds on a Table may overlap: double booking is impossible, including
-- two Combinations sharing a Table.
CREATE TABLE booking_holds (
    restaurant_id uuid NOT NULL,
    booking_id uuid NOT NULL,
    table_id uuid NOT NULL,
    hold_period tstzrange NOT NULL CHECK (NOT isempty(hold_period)),
    active boolean NOT NULL DEFAULT true,
    PRIMARY KEY (booking_id, table_id),
    FOREIGN KEY (restaurant_id, booking_id) REFERENCES bookings (restaurant_id, id) ON DELETE CASCADE,
    FOREIGN KEY (restaurant_id, table_id) REFERENCES tables (restaurant_id, id),
    EXCLUDE USING gist (table_id WITH =, hold_period WITH &&) WHERE (active)
);
SELECT isolate_by_restaurant('booking_holds');
