-- Setup changes that would affect Bookings.

-- Tables and Table Combinations are removed, not deleted: past Bookings keep
-- the record of which Tables they had. A removed name may be used again.
ALTER TABLE tables ADD COLUMN removed_at timestamptz;
ALTER TABLE tables DROP CONSTRAINT tables_restaurant_id_name_key;
CREATE UNIQUE INDEX tables_name ON tables (restaurant_id, name) WHERE removed_at IS NULL;

ALTER TABLE table_combinations ADD COLUMN removed_at timestamptz;
ALTER TABLE table_combinations DROP CONSTRAINT table_combinations_restaurant_id_name_key;
CREATE UNIQUE INDEX table_combinations_name ON table_combinations (restaurant_id, name)
    WHERE removed_at IS NULL;

-- What restaurant setup may know of Bookings: the active ones still to come,
-- with the Tables they hold. security_invoker keeps the Restaurant isolation
-- of the tables underneath.
CREATE VIEW upcoming_bookings WITH (security_invoker = true) AS
SELECT b.restaurant_id, b.id, b.seating_date, b.seating_starts, b.seating_ends,
       b.party_size, b.combination_id,
       coalesce(array_agg(h.table_id) FILTER (WHERE h.table_id IS NOT NULL), '{}') AS tables
FROM bookings b
LEFT JOIN booking_holds h ON h.booking_id = b.id AND h.active
WHERE b.status IN ('unverified', 'pending', 'confirmed')
  AND b.outcome IS NULL
  AND b.seating_ends > now()
GROUP BY b.id;
GRANT SELECT ON upcoming_bookings TO tablr_app;
