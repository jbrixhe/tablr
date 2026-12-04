-- The largest Party Size a Guest may request online (Q77); larger groups are
-- asked to call. Staff are not limited by it.
ALTER TABLE restaurants
    ADD COLUMN largest_online_party int NOT NULL DEFAULT 20
        CHECK (largest_online_party BETWEEN 1 AND 500);
