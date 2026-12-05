-- A Restaurant's website is rebuilt when what it shows changes: its Profile,
-- Weekly Schedule, name or languages (ADR 0002). The hook is a deploy hook
-- address (e.g. Cloudflare Pages) holding its own secret, so Tablr's request
-- role cannot read it; a job calls it once changes have settled.
CREATE TABLE site_hooks (
    restaurant_id uuid PRIMARY KEY REFERENCES restaurants (id),
    -- HTTPS, or plain HTTP to this machine (development, tests).
    url text NOT NULL CHECK (url ~ '^(https://|http://(localhost|127\.0\.0\.1)[:/])'),
    -- When something the website shows last changed.
    changed_at timestamptz,
    -- When the last call failed (cleared by a success), and up to which
    -- change the site was rebuilt.
    failed_at timestamptz,
    rebuilt_at timestamptz
);
SELECT isolate_by_restaurant('site_hooks');
REVOKE ALL ON site_hooks FROM tablr_app;

CREATE FUNCTION mark_site_changed() RETURNS trigger
LANGUAGE plpgsql SECURITY DEFINER SET search_path = public, pg_temp
AS $$
DECLARE
    changed uuid;
BEGIN
    IF TG_TABLE_NAME = 'restaurants' THEN
        changed := NEW.id;
    ELSIF TG_OP = 'DELETE' THEN
        changed := OLD.restaurant_id;
    ELSE
        changed := NEW.restaurant_id;
    END IF;
    UPDATE site_hooks SET changed_at = now() WHERE restaurant_id = changed;
    RETURN NULL;
END
$$;
REVOKE ALL ON FUNCTION mark_site_changed() FROM PUBLIC;

CREATE TRIGGER site_changed AFTER INSERT OR UPDATE OR DELETE ON restaurant_profiles
    FOR EACH ROW EXECUTE FUNCTION mark_site_changed();
CREATE TRIGGER site_changed AFTER INSERT OR UPDATE OR DELETE ON weekly_seatings
    FOR EACH ROW EXECUTE FUNCTION mark_site_changed();
CREATE TRIGGER site_changed AFTER UPDATE OF name, languages ON restaurants
    FOR EACH ROW EXECUTE FUNCTION mark_site_changed();
