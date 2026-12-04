//! The availability engine: which Seatings and Tables can take a Party Size, and which Table to assign (smallest fit, Requested Area as a hard requirement).
//!
//! Pure: no database, no clock, no I/O. Callers pass in the setup and the
//! existing Hold Periods, so every rule is testable without Postgres.
