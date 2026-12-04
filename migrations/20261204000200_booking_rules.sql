-- Booking rules, one set per Restaurant. NULL switches an optional rule off.
ALTER TABLE restaurants
    -- How far ahead Guests may book online (Booking Window).
    ADD COLUMN booking_window_days int NOT NULL DEFAULT 90
        CHECK (booking_window_days BETWEEN 1 AND 730),
    -- How long before arrival Guests must book online (Minimum Notice).
    ADD COLUMN minimum_notice_minutes int NOT NULL DEFAULT 60
        CHECK (minimum_notice_minutes BETWEEN 0 AND 10080),
    -- Party Size from which a Booking starts as Pending (Approval Threshold).
    ADD COLUMN approval_threshold int DEFAULT 8
        CHECK (approval_threshold >= 2),
    -- Time before a Seating after which Guests can no longer change or cancel.
    ADD COLUMN change_cutoff_minutes int
        CHECK (change_cutoff_minutes BETWEEN 0 AND 10080),
    -- Step between the arrival times offered to Guests.
    ADD COLUMN arrival_interval_minutes int NOT NULL DEFAULT 15
        CHECK (arrival_interval_minutes IN (5, 10, 15, 20, 30, 60));
