-- Restaurants and their layout: Areas, Tables, Table Combinations.
--
-- Child tables reference their parent together with restaurant_id, so a row
-- can never point at another Restaurant's Area or Table.

CREATE TABLE restaurants (
    id uuid PRIMARY KEY,
    name text NOT NULL CHECK (name <> ''),
    time_zone text NOT NULL DEFAULT 'Europe/Brussels',
    -- Languages offered to Guests; the first is the default.
    languages text[] NOT NULL DEFAULT '{fr,en}' CHECK (cardinality(languages) > 0),
    created_at timestamptz NOT NULL DEFAULT now()
);

-- A Restaurant row is visible to its own Actors only (keyed on id, not
-- restaurant_id); creating one goes through the privileged path.
ALTER TABLE restaurants ENABLE ROW LEVEL SECURITY;
CREATE POLICY restaurant_isolation ON restaurants
    USING (id = current_restaurant_id())
    WITH CHECK (id = current_restaurant_id());

CREATE TABLE areas (
    id uuid PRIMARY KEY,
    restaurant_id uuid NOT NULL REFERENCES restaurants (id),
    -- Shown to Guests: one text per language, e.g. {"fr": "Terrasse", "en": "Terrace"}.
    name jsonb NOT NULL CHECK (jsonb_typeof(name) = 'object'),
    position int NOT NULL DEFAULT 0,
    UNIQUE (restaurant_id, id)
);
SELECT isolate_by_restaurant('areas');

CREATE TABLE tables (
    id uuid PRIMARY KEY,
    restaurant_id uuid NOT NULL,
    area_id uuid NOT NULL,
    -- Internal label for Staff, e.g. "T4". Guests never choose a Table.
    name text NOT NULL CHECK (name <> ''),
    min_party_size int NOT NULL CHECK (min_party_size >= 1),
    max_party_size int NOT NULL CHECK (max_party_size >= min_party_size),
    UNIQUE (restaurant_id, id),
    UNIQUE (restaurant_id, name),
    FOREIGN KEY (restaurant_id, area_id) REFERENCES areas (restaurant_id, id)
);
SELECT isolate_by_restaurant('tables');

CREATE TABLE table_combinations (
    id uuid PRIMARY KEY,
    restaurant_id uuid NOT NULL REFERENCES restaurants (id),
    area_id uuid NOT NULL,
    name text NOT NULL CHECK (name <> ''),
    min_party_size int NOT NULL CHECK (min_party_size >= 1),
    max_party_size int NOT NULL CHECK (max_party_size >= min_party_size),
    UNIQUE (restaurant_id, id),
    UNIQUE (restaurant_id, name),
    FOREIGN KEY (restaurant_id, area_id) REFERENCES areas (restaurant_id, id)
);
SELECT isolate_by_restaurant('table_combinations');

CREATE TABLE table_combination_members (
    restaurant_id uuid NOT NULL,
    combination_id uuid NOT NULL,
    table_id uuid NOT NULL,
    PRIMARY KEY (combination_id, table_id),
    FOREIGN KEY (restaurant_id, combination_id)
        REFERENCES table_combinations (restaurant_id, id) ON DELETE CASCADE,
    FOREIGN KEY (restaurant_id, table_id) REFERENCES tables (restaurant_id, id)
);
SELECT isolate_by_restaurant('table_combination_members');
