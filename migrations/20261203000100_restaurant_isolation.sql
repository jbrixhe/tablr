-- Row-Level Security foundation (ADR 0005).
--
-- Request transactions run as tablr_app, which RLS applies to; they set
-- app.restaurant_id from the Actor. The privileged path (Agency, background
-- jobs) stays as the owner, which RLS does not apply to.

-- Roles are cluster-wide: tolerate them existing already, including when
-- several test databases migrate at the same time.
DO $$
BEGIN
    CREATE ROLE tablr_app NOLOGIN NOBYPASSRLS;
EXCEPTION WHEN duplicate_object OR unique_violation THEN
    NULL;
END $$;

DO $$
BEGIN
    EXECUTE format('GRANT tablr_app TO %I', current_user);
EXCEPTION WHEN duplicate_object OR unique_violation THEN
    NULL;
END $$;

GRANT USAGE ON SCHEMA public TO tablr_app;
ALTER DEFAULT PRIVILEGES IN SCHEMA public
    GRANT SELECT, INSERT, UPDATE, DELETE ON TABLES TO tablr_app;
ALTER DEFAULT PRIVILEGES IN SCHEMA public
    GRANT USAGE, SELECT ON SEQUENCES TO tablr_app;

-- The Restaurant of the current transaction, or NULL when none is set (then
-- every isolated table looks empty).
CREATE FUNCTION current_restaurant_id() RETURNS uuid
LANGUAGE sql STABLE
AS $$ SELECT nullif(current_setting('app.restaurant_id', true), '')::uuid $$;

-- Every table holding Restaurant data calls this in the migration creating it.
CREATE FUNCTION isolate_by_restaurant(tbl regclass) RETURNS void
LANGUAGE plpgsql
AS $$
BEGIN
    EXECUTE format('ALTER TABLE %s ENABLE ROW LEVEL SECURITY', tbl);
    EXECUTE format(
        'CREATE POLICY restaurant_isolation ON %s
            USING (restaurant_id = current_restaurant_id())
            WITH CHECK (restaurant_id = current_restaurant_id())',
        tbl
    );
END
$$;
