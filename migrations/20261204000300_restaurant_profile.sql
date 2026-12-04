-- The Restaurant Profile and the Restaurant's own Guest-facing texts. One row
-- per Restaurant, created the first time the Profile is saved. Cuisine and
-- feature keys come from Tablr's fixed lists (checked by the restaurants
-- module); translated texts are {"fr": "...", "en": "..."} objects.

CREATE TABLE restaurant_profiles (
    restaurant_id uuid PRIMARY KEY REFERENCES restaurants (id),
    cuisines text[] NOT NULL DEFAULT '{}' CHECK (cardinality(cuisines) <= 3),
    features text[] NOT NULL DEFAULT '{}',
    price_range smallint CHECK (price_range BETWEEN 1 AND 4), -- € to €€€€
    speciality jsonb NOT NULL DEFAULT '{}' CHECK (jsonb_typeof(speciality) = 'object'),
    description jsonb NOT NULL DEFAULT '{}' CHECK (jsonb_typeof(description) = 'object'),

    street text,
    postcode text,
    city text,
    country text CHECK (country IN ('BE', 'NL', 'LU', 'FR', 'DE')),
    CHECK (
        (street IS NULL) = (postcode IS NULL)
        AND (street IS NULL) = (city IS NULL)
        AND (street IS NULL) = (country IS NULL)
    ),
    -- Belgium and its neighbours.
    latitude double precision CHECK (latitude BETWEEN 41 AND 56),
    longitude double precision CHECK (longitude BETWEEN -6 AND 16),
    CHECK ((latitude IS NULL) = (longitude IS NULL)),

    phone text,
    email text,
    website text,
    -- Listed in the Directory unless the Restaurant opts out.
    listed boolean NOT NULL DEFAULT true,

    booking_note jsonb NOT NULL DEFAULT '{}' CHECK (jsonb_typeof(booking_note) = 'object'),
    confirmation_note jsonb NOT NULL DEFAULT '{}' CHECK (jsonb_typeof(confirmation_note) = 'object'),
    cancellation_policy jsonb NOT NULL DEFAULT '{}' CHECK (jsonb_typeof(cancellation_policy) = 'object'),

    updated_at timestamptz NOT NULL DEFAULT now()
);
SELECT isolate_by_restaurant('restaurant_profiles');
