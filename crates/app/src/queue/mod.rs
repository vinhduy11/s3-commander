//! The transfer queue (phase 4a): state, event reducer, speed and ETA, the job-event consumer and the
//! Cancel / Retry / Dismiss actions, ported from the former React frontend. No GPUI types: the phase 4b panel reads
//! `QueueStore` and calls `QueueActions`.
#![allow(dead_code)] // consumed by the phase 4b views

pub mod job_row;
pub mod queue_actions;
pub mod queue_api;
pub mod queue_events;
#[cfg(test)]
pub mod queue_fixtures;
pub mod queue_logic;
pub mod queue_store;
