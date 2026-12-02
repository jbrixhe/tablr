# Seating-based Hold Periods, stored as time ranges

A Booking is assigned its Tables when it is made and holds them for its Hold Period, which for now always covers the whole Seating (a meal period such as lunch or dinner), whatever the Guest's arrival time. Each Table can therefore be booked at most once per Seating. We chose this over variable booking lengths (by Party Size or time of day) because it is far simpler for Restaurants to set up and for the engine to reason about, at the cost of not turning a Table twice in one Seating.

To keep variable lengths possible later, the Hold Period is stored as a time range on the Booking (not as a reference to "the Seating"), and double booking is prevented by a PostgreSQL exclusion constraint on (Table, overlapping Hold Period) rather than a unique (Table, Seating) key. The API takes a date, arrival time and Party Size, never a Seating slot. Adding a new hold rule per Seating (e.g. a fixed length by Party Size from the arrival time) then only changes how the Hold Period is computed; the data, the constraint, availability search and the API stay the same.

## Consequences

- Availability is "which Tables are free over this time range", not "which Tables are unbooked in this Seating".
- Walk-ins must be entered by Staff as Bookings, or the Table they occupy will be sold online for the rest of the Seating.
- Requires the `btree_gist` PostgreSQL extension.
