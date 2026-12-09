//! Calendar feature: the `CalDAV`-backed task and event domain.
//!
//! Everything a consumer needs is re-exported here. The submodules stay private
//! so the feature has one façade; `calendar` itself has no Tauri dependency.

#[allow(unreachable_pub)]
pub(crate) mod caldav;
#[allow(unreachable_pub)]
pub(crate) mod domain;
mod event_query;
#[allow(unreachable_pub)]
pub(crate) mod history;
#[allow(unreachable_pub)]
pub(crate) mod ics;
#[allow(unreachable_pub)]
pub(crate) mod occurrences;
#[allow(unreachable_pub)]
pub(crate) mod session;
#[allow(unreachable_pub)]
pub(crate) mod store;
#[allow(unreachable_pub)]
pub(crate) mod task_dates;
#[allow(unreachable_pub)]
pub(crate) mod window;

pub use caldav::client::CalDavClient;
pub use caldav::model::{CalendarComponent, CalendarInfo};
pub use caldav::transport::HttpClient;
pub use caldav::{account, discovery};
pub use domain::*;
pub use event_query::query_event_instances;
pub use history::{redo, undo, HistoryChange, HistoryEntry, UndoOutcome, UndoState, UndoTarget};
pub use ics::{
    create_event_resource, create_task_resource, delete_event_component, delete_task_component,
    read_event_resource, read_task_resource, write_event_resource, write_task_resource,
};
pub use occurrences::{expand_event_instances, single_instance};
pub use session::{app_calendar, open, Session};
pub use store::ops::{apply, Fetched};
pub use store::{ops, query, Resource, ResourceItems, Store, StoreLoadStatus, StoreState};
pub use task_dates::expand_task_dates;
