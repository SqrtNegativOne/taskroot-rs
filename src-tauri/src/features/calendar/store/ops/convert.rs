//! Compound event-to-task conversion: creates the task and removes the event
//! under a single write lock and records one grouped undo entry.

use crate::error::AppError;
use crate::features::calendar::caldav::client::CalDavClient;
use crate::features::calendar::domain::{AppTask, CalendarDateTime, EventScope};
use crate::features::calendar::history::HistoryEntry;

use super::super::state::StoreState;
use super::event_delete::delete_event_unlocked;
use super::tasks::{create_task_unlocked, short_label};

/// Create `task` and delete `event_id` under `scope` as a single serialized
/// operation with one undo entry.
///
/// # Errors
///
/// Returns an error if creating the task fails (the event stays untouched) or
/// if deleting the event fails after the task was created.
pub async fn convert_event_to_task(
    state: &StoreState,
    client: &CalDavClient,
    event_id: &str,
    scope: EventScope,
    occurrence_start: Option<CalendarDateTime>,
    task: AppTask,
    default_task_list: Option<&str>,
) -> Result<AppTask, AppError> {
    let _write_guard = state.lock_writes().await;
    let (created, create_change) =
        create_task_unlocked(state, client, task, default_task_list).await?;

    let mut changes = vec![create_change];
    if let Some((_, delete_change)) =
        delete_event_unlocked(state, client, event_id, scope, occurrence_start).await?
    {
        changes.push(delete_change);
    }

    state.record_history(HistoryEntry::new(
        format!("Convert \"{}\" to task", short_label(&created.title)),
        changes,
    ));
    Ok(created)
}
