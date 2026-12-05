//! Tablr API server: configuration, logging and HTTP wiring. Domain modules are
//! separate crates under `crates/` (see ADR 0004).

pub mod admin;
pub mod auth;
pub mod config;
pub mod demo;
pub mod evening;
pub mod http;
pub mod people;
pub mod public;
pub mod rebuild;
pub mod seed;
pub mod setup;
pub mod setup_layout;
pub mod site;
pub mod staff;
pub mod telemetry;
