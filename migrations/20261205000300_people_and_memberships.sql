-- People with a login (the Agency, Managers and Staff), their Memberships,
-- and each Restaurant's Audit Log (ADR 0006: logins are Rauthy's, roles are
-- Tablr's).

-- A person exists once across Restaurants: the same Manager may run two.
CREATE TABLE people (
    id uuid PRIMARY KEY,
    -- Rauthy's user id (the ID token's `sub`), linked at the first login.
    rauthy_id text UNIQUE,
    email text NOT NULL UNIQUE CHECK (email = lower(email) AND email LIKE '%_@_%'),
    name text NOT NULL CHECK (name <> ''),
    -- Language of their emails and login pages.
    language text NOT NULL DEFAULT 'fr' CHECK (language IN ('fr', 'nl', 'en', 'de')),
    agency boolean NOT NULL DEFAULT false,
    created_at timestamptz NOT NULL DEFAULT now()
);

CREATE TABLE memberships (
    restaurant_id uuid NOT NULL REFERENCES restaurants (id),
    person_id uuid NOT NULL REFERENCES people (id),
    role text NOT NULL CHECK (role IN ('manager', 'staff')),
    invited_by uuid REFERENCES people (id),
    invited_at timestamptz NOT NULL DEFAULT now(),
    -- Their first login after the invitation.
    joined_at timestamptz,
    PRIMARY KEY (restaurant_id, person_id)
);
SELECT isolate_by_restaurant('memberships');
CREATE INDEX memberships_by_person ON memberships (person_id);

-- Inside a Restaurant, people are visible only through a Membership there.
-- They are created and changed only by Tablr itself: the privileged path, or
-- the function below for invitations.
ALTER TABLE people ENABLE ROW LEVEL SECURITY;
CREATE POLICY members_of_the_restaurant ON people
    USING (EXISTS (SELECT 1 FROM memberships m WHERE m.person_id = people.id));
REVOKE INSERT, UPDATE, DELETE ON people FROM tablr_app;

-- The person with this email, created if new. An existing person keeps the
-- name and language they have: one Restaurant cannot rename them in another.
CREATE FUNCTION person_for_invitation(p_email text, p_name text, p_language text)
RETURNS uuid
LANGUAGE plpgsql SECURITY DEFINER SET search_path = public, pg_temp
AS $$
DECLARE
    found uuid;
BEGIN
    IF current_restaurant_id() IS NULL THEN
        RAISE EXCEPTION 'invitations are made inside a Restaurant';
    END IF;
    INSERT INTO people (id, email, name, language)
    VALUES (uuidv7(), lower(p_email), p_name, p_language)
    ON CONFLICT (email) DO NOTHING
    RETURNING id INTO found;
    IF found IS NULL THEN
        SELECT id INTO found FROM people WHERE email = lower(p_email);
    END IF;
    RETURN found;
END
$$;
REVOKE ALL ON FUNCTION person_for_invitation(text, text, text) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION person_for_invitation(text, text, text) TO tablr_app;

-- What happened in a Restaurant, by whom. Rows are only ever added: Tablr
-- itself (tablr_app) cannot change or remove them.
CREATE TABLE audit_log (
    id uuid PRIMARY KEY,
    restaurant_id uuid NOT NULL REFERENCES restaurants (id),
    at timestamptz NOT NULL DEFAULT now(),
    -- Who: a person (a Member, or the Agency when `agency`), a Paired Device,
    -- or nobody for Tablr itself (a job). No foreign keys: the record outlives
    -- the people and devices in it.
    person_id uuid,
    device_id uuid,
    agency boolean NOT NULL DEFAULT false,
    action text NOT NULL CHECK (action ~ '^[a-z_]+(\.[a-z_]+)*$'),
    -- What changed, never Guest contact details.
    details jsonb NOT NULL DEFAULT '{}' CHECK (jsonb_typeof(details) = 'object')
);
SELECT isolate_by_restaurant('audit_log');
CREATE INDEX audit_log_by_time ON audit_log (restaurant_id, at DESC, id DESC);
REVOKE UPDATE, DELETE, TRUNCATE ON audit_log FROM tablr_app;
