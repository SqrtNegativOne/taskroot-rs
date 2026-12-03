//! Filtered event projection, preserving recurrence context independently of selection.

use super::domain::{AppEventFilter, AppEventSort, EventInstance, FilterGroup};
use super::occurrences::{expand_selected_event_instances, single_instance};
use super::store::{query, Store};

/// Filter, sort, project, and hydrate linked task statuses from `store`.
#[must_use]
pub fn query_event_instances(
    store: &Store,
    filters: &FilterGroup<AppEventFilter>,
    sorts: &[AppEventSort],
    search: &str,
    range: Option<(&str, &str)>,
) -> Vec<EventInstance> {
    let events = store.events();
    let selected = query::query_events(&events, filters, sorts, search);
    let mut instances = match range {
        Some((start, end)) => expand_selected_event_instances(&events, &selected, start, end),
        None => selected.iter().filter_map(single_instance).collect(),
    };
    for instance in &mut instances {
        if let Some(task_id) = instance.task_id.as_deref() {
            instance.task_status = store.task(task_id).and_then(|task| task.status.clone());
        }
    }
    instances
}

#[cfg(test)]
mod tests;
