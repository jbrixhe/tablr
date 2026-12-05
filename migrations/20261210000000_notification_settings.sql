-- Which emails a Restaurant gets about its Bookings, and where (M5).
-- Without a row: everything, to the email address in its Profile.
CREATE TABLE notification_settings (
    restaurant_id uuid PRIMARY KEY REFERENCES restaurants (id),
    -- NULL: the Profile's email address.
    email text CHECK (email = lower(email) AND email LIKE '%_@_%'),
    new_bookings boolean NOT NULL DEFAULT true,
    changes boolean NOT NULL DEFAULT true,
    cancellations boolean NOT NULL DEFAULT true,
    morning_summary boolean NOT NULL DEFAULT true
);
SELECT isolate_by_restaurant('notification_settings');
