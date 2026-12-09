//! In-memory `CalDAV` resource store.
//!
//! The resource map is filled from `CalDAV` at startup and on Refresh; edits
//! merge into the stored raw body and `PUT` it back immediately.

mod index;
pub mod model;
pub mod ops;
pub mod query;
pub mod state;

pub use model::{Resource, ResourceItems, Store};
pub use state::{StoreLoadStatus, StoreState};

#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_patches;
#[cfg(test)]
mod tests_resilience;
#[cfg(test)]
mod tests_serialization;
