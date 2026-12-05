-- Staff's own notes about a Guest ("prefers the terrace", "allergic to
-- shellfish"), kept with the Guest across visits.
ALTER TABLE guests
    ADD COLUMN note text CHECK (char_length(note) <= 1000);

-- Who called a Booking off, so a Guest's record counts only their own
-- cancellations, not those of a Seating the Restaurant cancelled.
ALTER TABLE bookings
    ADD COLUMN cancelled_by text CHECK (cancelled_by IN ('guest', 'staff', 'tablr'));
