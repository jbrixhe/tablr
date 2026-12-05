//! Shared foundations for every module: the Actor, typed ids, and database
//! access isolated per Restaurant (ADR 0004, 0005). The outbox arrives in M5.

pub mod actor;
pub mod audit;
pub mod db;
pub mod ids;
