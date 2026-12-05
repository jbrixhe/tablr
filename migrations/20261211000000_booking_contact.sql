-- The name, phone and email given for each Booking, which Staff see: who
-- is coming. A phone number or email can match a Guest Tablr already knows
-- under another name (D41, D51); the Guest record stays as it was.
ALTER TABLE bookings
    ADD COLUMN contact_name text,
    ADD COLUMN contact_phone text,
    ADD COLUMN contact_email text;
