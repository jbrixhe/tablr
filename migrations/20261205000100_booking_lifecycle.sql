-- The rest of a Booking's life: Expired for an Unverified Booking the Guest
-- did not confirm, the outcome on the night, and the Seating's name as booked.

ALTER TABLE bookings DROP CONSTRAINT bookings_status_check;
ALTER TABLE bookings
    ADD CONSTRAINT bookings_status_check CHECK (status IN
        ('unverified', 'pending', 'confirmed', 'cancelled', 'declined', 'expired')),
    ADD COLUMN outcome text CHECK (outcome IN ('arrived', 'no_show')),
    ADD CONSTRAINT bookings_outcome_when_confirmed
        CHECK (outcome IS NULL OR status = 'confirmed'),
    ADD COLUMN seating_name jsonb NOT NULL DEFAULT '{}'
        CHECK (jsonb_typeof(seating_name) = 'object'),
    ADD COLUMN status_changed_at timestamptz;

-- What the expiry job looks for every minute, across Restaurants.
CREATE INDEX bookings_due ON bookings (expires_at)
    WHERE status IN ('unverified', 'pending');
