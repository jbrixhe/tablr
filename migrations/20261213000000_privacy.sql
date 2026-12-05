-- Privacy (M8): how long a Restaurant keeps a Guest's record after their
-- last Booking, and when a Guest was anonymised (automatically, or because
-- a Manager deleted them at their request).
ALTER TABLE restaurants
    ADD COLUMN guest_retention_months int NOT NULL DEFAULT 24
        CHECK (guest_retention_months BETWEEN 6 AND 120);

ALTER TABLE guests ADD COLUMN anonymised_at timestamptz;

-- The sweeps look these up by age.
CREATE INDEX audit_log_at ON audit_log (at);
CREATE INDEX bookings_noted_ends ON bookings (seating_ends) WHERE note IS NOT NULL;

-- Deleting a Guest also deletes their Bookings' private links. The app may
-- find them by Booking, never read their tokens.
GRANT SELECT (booking_id, restaurant_id), DELETE ON manage_links TO tablr_app;
