-- The Weekly Schedule and Schedule Exceptions.
--
-- Seating times are minutes from midnight of the day the Seating belongs to,
-- in the Restaurant's time zone: the day runs from 06:00 (360) to 06:00 the
-- next day (1800), so an end of 1470 is 00:30 the next day.

CREATE TABLE weekly_seatings (
    restaurant_id uuid NOT NULL REFERENCES restaurants (id),
    weekday smallint NOT NULL CHECK (weekday BETWEEN 1 AND 7), -- 1 = Monday
    name jsonb NOT NULL CHECK (jsonb_typeof(name) = 'object'),
    starts int NOT NULL CHECK (starts >= 360 AND starts < 1440),
    last_arrival int NOT NULL,
    ends int NOT NULL CHECK (ends <= 1800),
    CHECK (starts <= last_arrival AND last_arrival < ends),
    -- The Seatings of a day may touch but not overlap.
    EXCLUDE USING gist (
        restaurant_id WITH =,
        weekday WITH =,
        int4range(starts, ends) WITH &&
    )
);
SELECT isolate_by_restaurant('weekly_seatings');

CREATE TABLE schedule_exceptions (
    id uuid PRIMARY KEY,
    restaurant_id uuid NOT NULL REFERENCES restaurants (id),
    first_day date NOT NULL,
    last_day date NOT NULL CHECK (last_day >= first_day),
    note text,
    UNIQUE (restaurant_id, id),
    -- Exceptions of a Restaurant never cover the same date.
    EXCLUDE USING gist (
        restaurant_id WITH =,
        daterange(first_day, last_day, '[]') WITH &&
    )
);
SELECT isolate_by_restaurant('schedule_exceptions');

-- An Exception without Seatings means closed.
CREATE TABLE exception_seatings (
    restaurant_id uuid NOT NULL,
    exception_id uuid NOT NULL,
    name jsonb NOT NULL CHECK (jsonb_typeof(name) = 'object'),
    starts int NOT NULL CHECK (starts >= 360 AND starts < 1440),
    last_arrival int NOT NULL,
    ends int NOT NULL CHECK (ends <= 1800),
    CHECK (starts <= last_arrival AND last_arrival < ends),
    FOREIGN KEY (restaurant_id, exception_id)
        REFERENCES schedule_exceptions (restaurant_id, id) ON DELETE CASCADE,
    EXCLUDE USING gist (
        exception_id WITH =,
        int4range(starts, ends) WITH &&
    )
);
SELECT isolate_by_restaurant('exception_seatings');
