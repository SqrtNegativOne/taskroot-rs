use crate::features::calendar::domain::{
    AppEvent, AppEventSort, AppTask, AppTaskSort, AppTaskStatus, CollectionId, EventFilterColumn,
    EventStatus, SortDirection, Tag, TaskFilterColumn,
};
use std::cmp::Ordering;

use super::columns::priority_number;

pub(super) fn compare_events(a: &AppEvent, b: &AppEvent, sorts: &[AppEventSort]) -> Ordering {
    for sort in sorts {
        let Some(column) = sort.column else {
            continue;
        };
        let ordering = apply_direction(compare_event_column(a, b, column), sort.direction.as_ref());
        if ordering != Ordering::Equal {
            return ordering;
        }
    }
    a.id.as_str().cmp(b.id.as_str())
}

fn compare_event_column(a: &AppEvent, b: &AppEvent, column: EventFilterColumn) -> Ordering {
    match column {
        EventFilterColumn::Title => a.title.to_lowercase().cmp(&b.title.to_lowercase()),
        EventFilterColumn::Status => {
            event_status_rank(a.status.as_ref()).cmp(&event_status_rank(b.status.as_ref()))
        }
        EventFilterColumn::Priority => {
            priority_number(a.priority.as_ref()).cmp(&priority_number(b.priority.as_ref()))
        }
        EventFilterColumn::Tags => {
            tag_names(a.tags.as_deref()).cmp(&tag_names(b.tags.as_deref()))
        }
        EventFilterColumn::RemoteCollectionId => {
            collection_href(a.remote_collection_id.as_ref())
                .cmp(collection_href(b.remote_collection_id.as_ref()))
        }
    }
}

pub(super) fn compare_tasks(a: &AppTask, b: &AppTask, sorts: &[AppTaskSort]) -> Ordering {
    for sort in sorts {
        let Some(column) = sort.column else {
            continue;
        };
        let ordering = apply_direction(compare_task_column(a, b, column), sort.direction.as_ref());
        if ordering != Ordering::Equal {
            return ordering;
        }
    }
    a.id.as_str().cmp(b.id.as_str())
}

fn compare_task_column(a: &AppTask, b: &AppTask, column: TaskFilterColumn) -> Ordering {
    match column {
        TaskFilterColumn::Id => a.id.as_str().cmp(b.id.as_str()),
        TaskFilterColumn::Title => a.title.to_lowercase().cmp(&b.title.to_lowercase()),
        TaskFilterColumn::Status => {
            status_rank(a.status.as_ref()).cmp(&status_rank(b.status.as_ref()))
        }
        TaskFilterColumn::Priority => {
            priority_number(a.priority.as_ref()).cmp(&priority_number(b.priority.as_ref()))
        }
        TaskFilterColumn::Start => compare_opt(a.start, b.start),
        TaskFilterColumn::Due => compare_opt(a.due, b.due),
        TaskFilterColumn::Added => compare_opt(a.added, b.added),
        TaskFilterColumn::Tags => {
            tag_names(a.tags.as_deref()).cmp(&tag_names(b.tags.as_deref()))
        }
        TaskFilterColumn::RemoteCollectionId => {
            collection_href(a.remote_collection_id.as_ref())
                .cmp(collection_href(b.remote_collection_id.as_ref()))
        }
    }
}

const fn apply_direction(ordering: Ordering, direction: Option<&SortDirection>) -> Ordering {
    match direction {
        Some(SortDirection::Desc) => ordering.reverse(),
        _ => ordering,
    }
}

fn compare_opt<T: Ord>(a: Option<T>, b: Option<T>) -> Ordering {
    match (a, b) {
        (Some(a), Some(b)) => a.cmp(&b),
        (Some(_), None) => Ordering::Less,
        (None, Some(_)) => Ordering::Greater,
        (None, None) => Ordering::Equal,
    }
}

fn collection_href(id: Option<&CollectionId>) -> &str {
    id.map_or("", |id| id.as_str())
}

fn tag_names(tags: Option<&[Tag]>) -> String {
    tags.map_or_else(String::new, |tags| {
        tags.iter()
            .map(|tag| tag.name.as_str())
            .collect::<Vec<_>>()
            .join(",")
    })
}

const fn status_rank(status: Option<&AppTaskStatus>) -> u8 {
    match status {
        Some(AppTaskStatus::Todo) => 0,
        Some(AppTaskStatus::NextUp) => 1,
        Some(AppTaskStatus::Done) => 2,
        Some(AppTaskStatus::Cancelled) => 3,
        None => 4,
    }
}

const fn event_status_rank(status: Option<&EventStatus>) -> u8 {
    match status {
        Some(EventStatus::Confirmed) => 0,
        Some(EventStatus::Tentative) => 1,
        Some(EventStatus::Cancelled) => 2,
        None => 3,
    }
}
