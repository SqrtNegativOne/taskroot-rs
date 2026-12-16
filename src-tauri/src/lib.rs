#![warn(clippy::pedantic, clippy::nursery)]
#![warn(unreachable_pub)]
#![deny(clippy::unwrap_used)]
#![deny(clippy::expect_used)]
#![allow(clippy::doc_markdown)]

pub mod bootstrap;
pub mod cli;
pub mod error;
pub mod features;
pub mod ipc;
pub mod ipc_events;
pub mod perf;
pub mod platform;
pub mod settings;
pub mod storage;
#[cfg(test)]
pub mod test_support;

pub use bootstrap::run;

#[cfg(test)]
mod architecture_tests;
