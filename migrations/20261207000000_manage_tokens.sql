-- A Guest manages their Booking through a private link. Only the SHA-256 of
-- its token is kept; Staff Bookings have none.
ALTER TABLE bookings ADD COLUMN manage_token_hash bytea UNIQUE;
