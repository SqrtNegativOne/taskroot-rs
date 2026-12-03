use super::*;
use crate::features::calendar::domain::{
    AppEvent, AppEventFilterColumn, AppTask, AppTaskStatus, EventStatus, FilterNode,
    FilterOperator, LogicalOperator, SortDirection, TaskId,
};
use crate::features::calendar::ics::read_event_resource;
use crate::features::calendar::store::{Resource, ResourceItems};
use crate::test_support::ics::{series, with_exception};
use serde_json::json;

const RANGE: Option<(&str, &str)> = Some(("2026-11-02T00:00:00Z", "2026-11-02T23:59:59Z"));

fn rows() -> Vec<AppEvent> {
    let mut events =
        read_event_resource(&with_exception(series()), "/series.ics", "/events/").unwrap();
    events[0].title = "Master".into();
    events[1].title = "Moved".into();
    events
}

fn store_with_events(events: Vec<AppEvent>) -> Store {
    let mut store = Store::new();
    store.insert_resource(Resource {
        href: "/events/series.ics".to_string(),
        collection: "/events/".to_string(),
        etag: None,
        raw: String::new(),
        items: ResourceItems::Events(events),
    });
    store
}

fn title(value: &str) -> FilterGroup<AppEventFilter> {
    FilterGroup::from(vec![AppEventFilter {
        column: Some(AppEventFilterColumn::Title),
        operator: Some(FilterOperator::Is),
        value: Some(json!([value])),
    }])
}

#[test]
fn a_filtered_out_override_does_not_resurrect_the_original_slot() {
    let store = store_with_events(rows());
    let instances = query_event_instances(&store, &title("Master"), &[], "", RANGE);
    assert!(
        instances.is_empty(),
        "the original slot remains suppressed even when its replacement does not match"
    );
}

#[test]
fn a_matching_override_inherits_the_filtered_out_master_rule_and_frequency() {
    let events = rows();
    let expected_id = events[1].id.clone();
    let expected_rrule = events[0].rrule.clone();
    let store = store_with_events(events);

    let instances = query_event_instances(&store, &title("Moved"), &[], "", RANGE);
    assert_eq!(instances.len(), 1);
    assert_eq!(instances[0].id, expected_id);
    assert_eq!(instances[0].rrule, expected_rrule);
    assert!(
        instances[0].is_frequent,
        "a moved occurrence of a weekly series inherits is_frequent"
    );
    assert_eq!(
        instances[0].occurrence_start.to_string(),
        "2026-11-02T11:00:00"
    );
}

#[test]
fn nested_filters_and_search_do_not_discard_cancellation_tombstones() {
    let mut events = rows();
    events[1].status = Some(EventStatus::Cancelled);
    let store = store_with_events(events);
    let filters = FilterGroup {
        operator: LogicalOperator::And,
        children: vec![
            FilterNode::Group {
                operator: LogicalOperator::Or,
                children: title("Master").children,
            },
            FilterNode::Condition {
                filter: AppEventFilter {
                    column: Some(AppEventFilterColumn::Status),
                    operator: Some(FilterOperator::Is),
                    value: Some(json!(["confirmed"])),
                },
            },
        ],
    };
    let filtered = query_event_instances(&store, &filters, &[], "", RANGE);
    assert!(
        filtered.is_empty(),
        "cancelled occurrence reappeared: {filtered:?}"
    );
    let searched = query_event_instances(&store, &FilterGroup::default(), &[], "Master", RANGE);
    assert!(
        searched.is_empty(),
        "search resurrected a cancellation: {searched:?}"
    );
}

#[test]
fn filtered_all_day_cancellations_keep_the_original_date_suppressed() {
    let mut events = rows();
    for event in &mut events {
        event.start_time = "2026-11-02".parse().unwrap();
        event.end_time = "2026-11-03".parse().unwrap();
        event.is_all_day = Some(true);
    }
    events[1].original_start_time = Some("2026-11-02".parse().unwrap());
    events[1].status = Some(EventStatus::Cancelled);
    let store = store_with_events(events);
    let instances = query_event_instances(
        &store,
        &title("Master"),
        &[],
        "",
        Some(("2026-11-02", "2026-11-02")),
    );
    assert!(
        instances.is_empty(),
        "cancelled all-day date reappeared: {instances:?}"
    );
}

#[test]
fn filtered_projection_preserves_row_sorting_and_range_less_behavior() {
    let events = rows();
    let expected_override_id = events[1].id.clone();
    let store = store_with_events(events);
    let sort = [AppEventSort {
        column: Some(AppEventFilterColumn::Title),
        direction: Some(SortDirection::Desc),
    }];
    let range = Some(("2026-10-19T00:00:00Z", "2026-11-02T23:59:59Z"));
    let expanded = query_event_instances(&store, &FilterGroup::default(), &sort, "", range);
    assert_eq!(
        expanded
            .iter()
            .map(|instance| instance.title.as_str())
            .collect::<Vec<_>>(),
        ["Moved", "Master", "Master"]
    );
    let unexpanded = query_event_instances(&store, &FilterGroup::default(), &sort, "", None);
    assert_eq!(unexpanded.len(), 2);
    assert_eq!(unexpanded[0].id, expected_override_id);
    assert_eq!(
        unexpanded[1].occurrence_start.to_string(),
        "2026-10-19T11:00:00"
    );
}

#[test]
fn query_event_instances_hydrates_linked_task_status_from_store() {
    let mut events = rows();
    events[0].task_id = Some(TaskId::from("linked-task"));
    let mut store = store_with_events(events);
    store.insert_resource(Resource {
        href: "/tasks/linked-task.ics".to_string(),
        collection: "/tasks/".to_string(),
        etag: None,
        raw: String::new(),
        items: ResourceItems::Tasks(vec![AppTask {
            id: TaskId::from("linked-task"),
            title: "Linked".to_string(),
            status: Some(AppTaskStatus::Done),
            priority: None,
            tags: None,
            parent_task: None,
            dependencies: None,
            est: None,
            time_spent: None,
            added: None,
            remote_id: None,
            remote_collection_id: None,
            notes: None,
            start: None,
            due: None,
            completed_at: None,
            rrule: None,
            geo: None,
            alarms: None,
            timezone: None,
            updated_at: None,
            etag: None,
        }]),
    });

    let instances = query_event_instances(
        &store,
        &title("Master"),
        &[],
        "",
        Some(("2026-10-19T00:00:00Z", "2026-10-19T23:59:59Z")),
    );
    assert_eq!(instances.len(), 1);
    assert_eq!(instances[0].task_status, Some(AppTaskStatus::Done));
    assert!(instances[0].is_frequent);
}
