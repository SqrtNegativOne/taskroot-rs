//! Store query, index, and write-operation tests.

use super::model::Store;
use super::query;
use super::state::StoreState;
use crate::features::calendar::domain::FilterGroup;
use crate::features::calendar::domain::{
    AppTask, AppTaskFilter, TaskFilterColumn, EventPatch, EventScope, FilterOperator, TaskId,
    TaskPatch, TaskPriority,
};
use serde_json::json;

use crate::features::calendar::caldav::client::CalDavClient;
use crate::features::calendar::caldav::model::{CalendarComponent, CalendarInfo};
use crate::features::calendar::occurrences::expand_event_instances;
use crate::test_support::caldav::start_server;
use crate::test_support::ics::{all_day, series, with_exception};
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

const SERIES_HREF: &str = "/cal/series.ics";
const SERIES_COLLECTION: &str = "/cal/";

fn store_with_series(raw: &str) -> Store {
    let mut store = Store::new();
    store.calendars = vec![CalendarInfo {
        href: SERIES_COLLECTION.to_string(),
        display_name: "Cal".to_string(),
        component: CalendarComponent::VEvent,
        ..CalendarInfo::default()
    }];
    store
        .set_resource(SERIES_HREF, SERIES_COLLECTION, Some("\"etag\""), raw)
        .unwrap();
    store
}

async fn editing_server() -> (MockServer, CalDavClient) {
    let (server, client) = start_server().await;
    Mock::given(method("PUT"))
        .and(path(SERIES_HREF))
        .respond_with(ResponseTemplate::new(204).insert_header("ETag", "\"next\""))
        .mount(&server)
        .await;
    Mock::given(method("DELETE"))
        .respond_with(ResponseTemplate::new(204))
        .mount(&server)
        .await;
    (server, client)
}

fn occurrence_starts(store: &Store, start: &str, end: &str) -> Vec<String> {
    expand_event_instances(&store.events(), start, end)
        .into_iter()
        .map(|instance| instance.occurrence_start.to_string())
        .collect()
}

/// Every timed instance's UTC start, sorted, so an exception's moved slot is
/// comparable regardless of expansion order.
fn timed_starts(store: &Store, start: &str, end: &str) -> Vec<String> {
    let mut starts: Vec<String> = expand_event_instances(&store.events(), start, end)
        .into_iter()
        .filter_map(|instance| match instance.timing {
            crate::features::calendar::domain::EventTiming::Timed { start, .. } => {
                Some(start.to_rfc3339())
            }
            crate::features::calendar::domain::EventTiming::AllDay { .. } => None,
        })
        .collect();
    starts.sort();
    starts
}

const OCTOBER_RANGE: (&str, &str) = ("2026-10-19T00:00:00Z", "2026-11-02T23:59:59Z");

const TASK_WITH_TAGS: &str = include_str!("../ics/fixtures/tasks-org-task-alarm.ics");

#[test]
fn tag_names_are_deduped_and_sorted_across_events_and_tasks() {
    let mut store = Store::new();
    store
        .set_resource("/cal/event.ics", "/cal/", None, all_day())
        .unwrap();
    store
        .set_resource("/cal/task.ics", "/cal/", None, TASK_WITH_TAGS)
        .unwrap();

    assert_eq!(store.tag_names(), vec!["Garden", "Holiday", "Home"]);
}

fn series_raw(store: &Store) -> &str {
    &store.resource_for_event("series").unwrap().raw
}

#[tokio::test]
async fn full_load_replaces_the_store_with_the_server_contents() {
    use super::ops;
    use wiremock::matchers::body_string_contains;

    const COLLECTION: &str = "/me/2f07f5a4-5fc2-bc5c-b6de-31053f2b5d33/";

    let (server, client) = start_server().await;
    let raw = all_day()
        .replace(
            "UID:dsh-20261017-first-day-of-durga@dsh-import",
            "UID:fresh",
        )
        .replace("\r\n", "\n");
    let body = format!(
        "<?xml version='1.0' encoding='utf-8'?><multistatus xmlns=\"DAV:\" \
         xmlns:C=\"urn:ietf:params:xml:ns:caldav\"><response><href>{COLLECTION}fresh.ics</href>\
         <propstat><prop><getetag>\"etag\"</getetag><C:calendar-data>{raw}</C:calendar-data></prop>\
         <status>HTTP/1.1 200 OK</status></propstat></response></multistatus>",
    );
    Mock::given(method("REPORT"))
        .and(path(COLLECTION))
        .and(body_string_contains("<c:calendar-query"))
        .respond_with(ResponseTemplate::new(207).set_body_string(body))
        .mount(&server)
        .await;

    let mut store = Store::new();
    store
        .set_resource("/cal/stale.ics", "/cal/", None, all_day())
        .unwrap();
    store.calendars = vec![CalendarInfo {
        href: COLLECTION.to_string(),
        display_name: "SqrtCal".to_string(),
        component: CalendarComponent::VEvent,
        ..CalendarInfo::default()
    }];

    ops::full_load(&mut store, &client).await.unwrap();

    assert_eq!(store.resources.len(), 1, "stale resources are dropped");
    assert!(store
        .event("dsh-20261017-first-day-of-durga@dsh-import")
        .is_none());
    assert_eq!(
        store.event("fresh").map(|event| event.title.as_str()),
        Some("First Day of Durga")
    );
}

#[tokio::test]
async fn deleting_one_occurrence_excludes_it_and_keeps_the_rule() {
    use super::ops;

    let (_server, client) = editing_server().await;
    let state = StoreState::new(store_with_series(series()));

    ops::delete_event(
        &state,
        &client,
        "series",
        EventScope::This,
        Some("2026-10-26T11:00:00".parse().unwrap()),
    )
    .await
    .unwrap();

    let (raw, starts) = state
        .read(|store| {
            (
                series_raw(store).to_string(),
                occurrence_starts(store, OCTOBER_RANGE.0, OCTOBER_RANGE.1),
            )
        })
        .await;
    assert!(
        raw.contains("EXDATE;TZID=Asia/Kolkata:20261026T110000"),
        "the occurrence must be excluded in the event's zone: {raw}"
    );
    assert!(
        raw.contains("RRULE:FREQ=WEEKLY"),
        "the rule is untouched: {raw}"
    );
    assert_eq!(
        starts,
        vec!["2026-10-19T11:00:00", "2026-11-02T11:00:00"],
        "only the excluded occurrence disappears"
    );
}

#[tokio::test]
async fn deleting_this_and_following_truncates_the_rule_and_drops_later_exceptions() {
    use super::ops;

    let (_server, client) = editing_server().await;
    let state = StoreState::new(store_with_series(&with_exception(series())));

    ops::delete_event(
        &state,
        &client,
        "series",
        EventScope::Following,
        Some("2026-10-26T11:00:00".parse().unwrap()),
    )
    .await
    .unwrap();

    let (raw, starts) = state
        .read(|store| {
            (
                series_raw(store).to_string(),
                occurrence_starts(store, OCTOBER_RANGE.0, OCTOBER_RANGE.1),
            )
        })
        .await;
    assert!(
        raw.contains("UNTIL=20261026T052959Z"),
        "the rule ends one second before 11:00 IST: {raw}"
    );
    assert!(
        !raw.contains("RECURRENCE-ID"),
        "an exception after the cutoff must not survive: {raw}"
    );
    assert_eq!(starts, vec!["2026-10-19T11:00:00"]);
}

#[tokio::test]
async fn deleting_all_removes_the_whole_resource_when_an_exception_was_selected() {
    use super::ops;

    let (_server, client) = editing_server().await;
    let state = StoreState::new(store_with_series(&with_exception(series())));

    ops::delete_event(
        &state,
        &client,
        "series@2026-11-02T11:00:00",
        EventScope::All,
        None,
    )
    .await
    .unwrap();

    assert!(
        state.read(|store| store.resources.is_empty()).await,
        "the series resource is gone"
    );
}

#[tokio::test]
async fn rescheduling_one_occurrence_writes_an_exception_and_leaves_the_series() {
    use super::ops;

    let (_server, client) = editing_server().await;
    let state = StoreState::new(store_with_series(series()));

    ops::reschedule_event(
        &state,
        &client,
        ops::Reschedule {
            id: "series".to_string(),
            start_time: "2026-10-26T08:30:00Z".parse().unwrap(),
            end_time: "2026-10-26T09:00:00Z".parse().unwrap(),
            is_all_day: false,
            scope: EventScope::This,
            occurrence_start: Some("2026-10-26T11:00:00".parse().unwrap()),
            timezone: None,
        },
    )
    .await
    .unwrap();

    let (raw, starts) = state
        .read(|store| {
            (
                series_raw(store).to_string(),
                timed_starts(store, OCTOBER_RANGE.0, OCTOBER_RANGE.1),
            )
        })
        .await;
    assert!(
        raw.contains("RECURRENCE-ID;TZID=Asia/Kolkata:20261026T110000"),
        "the moved occurrence becomes an exception: {raw}"
    );
    assert!(
        raw.contains("DTSTART;TZID=Asia/Kolkata:20261026T140000"),
        "the exception keeps the wall clock (08:30Z is 14:00 IST): {raw}"
    );
    assert!(raw.contains("DTSTART;TZID=Asia/Kolkata:20261019T110000"));
    assert_eq!(
        starts,
        vec![
            "2026-10-19T05:30:00+00:00",
            "2026-10-26T08:30:00+00:00",
            "2026-11-02T05:30:00+00:00"
        ],
        "the moved occurrence replaces its slot and the others keep theirs"
    );
}

#[tokio::test]
async fn rescheduling_the_series_moves_the_master() {
    use super::ops;

    let (_server, client) = editing_server().await;
    let state = StoreState::new(store_with_series(series()));

    ops::reschedule_event(
        &state,
        &client,
        ops::Reschedule {
            id: "series".to_string(),
            start_time: "2026-10-19T09:30:00Z".parse().unwrap(),
            end_time: "2026-10-19T10:00:00Z".parse().unwrap(),
            is_all_day: false,
            scope: EventScope::All,
            occurrence_start: None,
            timezone: None,
        },
    )
    .await
    .unwrap();

    let (raw, starts) = state
        .read(|store| {
            (
                series_raw(store).to_string(),
                occurrence_starts(store, OCTOBER_RANGE.0, OCTOBER_RANGE.1),
            )
        })
        .await;
    assert!(
        raw.contains("DTSTART;TZID=Asia/Kolkata:20261019T150000"),
        "{raw}"
    );
    assert!(raw.contains("RRULE:FREQ=WEEKLY"), "{raw}");
    assert_eq!(
        starts,
        vec![
            "2026-10-19T15:00:00",
            "2026-10-26T15:00:00",
            "2026-11-02T15:00:00"
        ]
    );
}

#[tokio::test]
async fn moving_a_series_from_one_occurrence_is_refused() {
    use super::ops;

    let (_server, client) = editing_server().await;
    let state = StoreState::new(store_with_series(series()));

    let error = ops::reschedule_event(
        &state,
        &client,
        ops::Reschedule {
            id: "series".to_string(),
            start_time: "2026-10-26T08:30:00Z".parse().unwrap(),
            end_time: "2026-10-26T09:00:00Z".parse().unwrap(),
            is_all_day: false,
            scope: EventScope::Following,
            occurrence_start: Some("2026-10-26T11:00:00".parse().unwrap()),
            timezone: None,
        },
    )
    .await
    .expect_err("rescheduling from an occurrence would shift every earlier one");

    assert_eq!(error.code(), "invalid-input");
}

#[tokio::test]
async fn rescheduling_an_all_day_event_to_timed_stamps_the_timezone() {
    use super::ops;

    let (_server, client) = editing_server().await;
    let state = StoreState::new(store_with_series(all_day()));
    let id = state
        .read(|store| store.events()[0].id.to_string())
        .await;

    ops::reschedule_event(
        &state,
        &client,
        ops::Reschedule {
            id: id.clone(),
            start_time: "2026-12-08T04:30:00Z".parse().unwrap(),
            end_time: "2026-12-08T07:30:00Z".parse().unwrap(),
            is_all_day: false,
            scope: EventScope::All,
            occurrence_start: None,
            timezone: Some("Asia/Kolkata".to_string()),
        },
    )
    .await
    .unwrap();

    let (raw, event) = state
        .read(|store| {
            (
                store.resource_for_event(&id).unwrap().raw.clone(),
                store.event(&id).unwrap().clone(),
            )
        })
        .await;
    assert!(
        raw.contains("DTSTART;TZID=Asia/Kolkata:20261208T100000"),
        "expected zoned local wall clock, got: {raw}"
    );
    assert!(
        raw.contains("DTEND;TZID=Asia/Kolkata:20261208T130000"),
        "expected zoned local wall clock, got: {raw}"
    );
    assert_eq!(event.timezone.as_deref(), Some("Asia/Kolkata"));
    assert_eq!(event.start_time.to_string(), "2026-12-08T10:00:00");
    assert_eq!(event.end_time.to_string(), "2026-12-08T13:00:00");
}

#[tokio::test]
async fn rescheduling_a_floating_timed_event_keeps_it_floating_in_local_time() {
    use super::ops;
    use crate::features::calendar::CalendarDateTime;
    use chrono::{Local, TimeZone};

    let raw_floating = concat!(
        "BEGIN:VCALENDAR\r\n",
        "VERSION:2.0\r\n",
        "BEGIN:VEVENT\r\n",
        "UID:floating\r\n",
        "DTSTART:20261208T090000\r\n",
        "DTEND:20261208T100000\r\n",
        "SUMMARY:Floating\r\n",
        "DTSTAMP:20261201T000000Z\r\n",
        "END:VEVENT\r\n",
        "END:VCALENDAR\r\n",
    );
    let (_server, client) = editing_server().await;
    let state = StoreState::new(store_with_series(raw_floating));

    let new_start_utc = Local
        .with_ymd_and_hms(2026, 12, 8, 10, 0, 0)
        .earliest()
        .unwrap()
        .with_timezone(&chrono::Utc);
    let new_end_utc = Local
        .with_ymd_and_hms(2026, 12, 8, 13, 0, 0)
        .earliest()
        .unwrap()
        .with_timezone(&chrono::Utc);

    ops::reschedule_event(
        &state,
        &client,
        ops::Reschedule {
            id: "floating".to_string(),
            start_time: CalendarDateTime::Utc(new_start_utc),
            end_time: CalendarDateTime::Utc(new_end_utc),
            is_all_day: false,
            scope: EventScope::All,
            occurrence_start: None,
            timezone: Some("Asia/Kolkata".to_string()),
        },
    )
    .await
    .unwrap();

    let (raw, event) = state
        .read(|store| {
            (
                store.resource_for_event("floating").unwrap().raw.clone(),
                store.event("floating").unwrap().clone(),
            )
        })
        .await;
    assert!(
        raw.contains("DTSTART:20261208T100000\r\n"),
        "expected floating local wall clock, got: {raw}"
    );
    assert!(
        raw.contains("DTEND:20261208T130000\r\n"),
        "expected floating local wall clock, got: {raw}"
    );
    assert!(!raw.contains("TZID="));
    assert_eq!(event.timezone, None);
    assert_eq!(event.start_time.to_string(), "2026-12-08T10:00:00");
    assert_eq!(event.end_time.to_string(), "2026-12-08T13:00:00");
}

#[tokio::test]
async fn rescheduling_a_utc_event_preserves_utc_z_format() {
    use super::ops;

    let raw_utc = concat!(
        "BEGIN:VCALENDAR\r\n",
        "VERSION:2.0\r\n",
        "BEGIN:VEVENT\r\n",
        "UID:utc-evt\r\n",
        "DTSTART:20261208T043000Z\r\n",
        "DTEND:20261208T053000Z\r\n",
        "SUMMARY:UTC meeting\r\n",
        "DTSTAMP:20261201T000000Z\r\n",
        "END:VEVENT\r\n",
        "END:VCALENDAR\r\n",
    );
    let (_server, client) = editing_server().await;
    let state = StoreState::new(store_with_series(raw_utc));

    ops::reschedule_event(
        &state,
        &client,
        ops::Reschedule {
            id: "utc-evt".to_string(),
            start_time: "2026-12-08T06:00:00Z".parse().unwrap(),
            end_time: "2026-12-08T07:00:00Z".parse().unwrap(),
            is_all_day: false,
            scope: EventScope::All,
            occurrence_start: None,
            timezone: Some("Asia/Kolkata".to_string()),
        },
    )
    .await
    .unwrap();

    let (raw, event) = state
        .read(|store| {
            (
                store.resource_for_event("utc-evt").unwrap().raw.clone(),
                store.event("utc-evt").unwrap().clone(),
            )
        })
        .await;
    assert!(raw.contains("DTSTART:20261208T060000Z\r\n"), "{raw}");
    assert!(raw.contains("DTEND:20261208T070000Z\r\n"), "{raw}");
    assert_eq!(event.timezone.as_deref(), Some("UTC"));
}

#[tokio::test]
async fn deleting_this_on_a_non_recurring_event_deletes_it() {
    use super::ops;

    let (_server, client) = editing_server().await;
    let state = StoreState::new(store_with_series(all_day()));

    ops::delete_event(
        &state,
        &client,
        "dsh-20261017-first-day-of-durga@dsh-import",
        EventScope::This,
        None,
    )
    .await
    .unwrap();

    assert!(
        state.read(|store| store.resources.is_empty()).await,
        "a one-off event has no occurrence to except; it is removed outright"
    );
}

fn task(id: &str, title: &str, priority: TaskPriority) -> AppTask {
    AppTask {
        id: TaskId::from(id),
        title: title.to_string(),
        status: Some(crate::features::calendar::domain::AppTaskStatus::Todo),
        priority: Some(priority),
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
    }
}

#[test]
fn priority_filter_compares_the_numeric_bucket() {
    let tasks = vec![
        task("a", "Urgent", TaskPriority::Urgent),
        task("b", "Low", TaskPriority::Low),
    ];
    let filtered = query::query_tasks(
        &tasks,
        &FilterGroup::from(vec![AppTaskFilter {
            column: Some(TaskFilterColumn::Priority),
            operator: Some(FilterOperator::Is),
            value: Some(json!([4])),
        }]),
        &[],
        "",
    );

    assert_eq!(filtered.len(), 1);
    assert_eq!(filtered[0].id.as_str(), "a");
}

#[test]
fn empty_filter_values_do_not_match_anything() {
    let tasks = vec![task("a", "Alpha", TaskPriority::Medium)];
    let filtered = query::query_tasks(
        &tasks,
        &FilterGroup::from(vec![AppTaskFilter {
            column: Some(TaskFilterColumn::Status),
            operator: Some(FilterOperator::IsNot),
            value: Some(json!([])),
        }]),
        &[],
        "",
    );

    assert_eq!(filtered.len(), 1, "an empty exclusion set filters nothing");
}

fn calendar(
    href: &str,
    summary: &str,
    component: CalendarComponent,
    writable: bool,
) -> CalendarInfo {
    CalendarInfo {
        href: href.to_string(),
        display_name: summary.to_string(),
        component,
        writable,
        ..CalendarInfo::default()
    }
}

fn store_with_calendars() -> Store {
    let mut store = Store::new();
    store.calendars = vec![
        calendar("/cal/tasks/", "Tasks", CalendarComponent::VTodo, true),
        calendar("/cal/tasks2/", "Tasks 2", CalendarComponent::VTodo, true),
        calendar(
            "/cal/readonly/",
            "Read-only",
            CalendarComponent::VTodo,
            false,
        ),
        calendar("/cal/events/", "Events", CalendarComponent::VEvent, true),
        calendar("/cal/events2/", "Events 2", CalendarComponent::VEvent, true),
        calendar(
            "/cal/mismatch/",
            "Wrong component",
            CalendarComponent::VEvent,
            true,
        ),
    ];
    store
}

fn default_href<'a>(
    store: &'a Store,
    component: CalendarComponent,
    configured: Option<&str>,
) -> Option<&'a str> {
    store
        .default_calendar(component, None, configured)
        .map(|calendar| calendar.href.as_str())
}

#[test]
fn default_calendar_uses_each_configured_list() {
    let store = store_with_calendars();

    assert_eq!(
        default_href(&store, CalendarComponent::VTodo, Some("/cal/tasks2/")),
        Some("/cal/tasks2/")
    );
    assert_eq!(
        default_href(&store, CalendarComponent::VEvent, Some("/cal/events2/")),
        Some("/cal/events2/")
    );
}

#[test]
fn default_calendar_falls_back_to_the_first_writable_list() {
    let store = store_with_calendars();

    assert_eq!(
        default_href(&store, CalendarComponent::VTodo, None),
        Some("/cal/tasks/")
    );
    assert_eq!(
        default_href(&store, CalendarComponent::VEvent, Some("")),
        Some("/cal/events/")
    );
}

#[test]
fn default_calendar_ignores_a_deleted_wrong_component_or_read_only_default() {
    let store = store_with_calendars();
    for configured in ["/cal/missing/", "/cal/mismatch/", "/cal/readonly/"] {
        assert_eq!(
            default_href(&store, CalendarComponent::VTodo, Some(configured)),
            Some("/cal/tasks/"),
            "{configured} must not be selected for a task"
        );
    }
}

#[test]
fn an_explicit_calendar_request_wins_over_the_configured_default() {
    let store = store_with_calendars();

    let selected = store.default_calendar(
        CalendarComponent::VTodo,
        Some("/cal/tasks2/"),
        Some("/cal/tasks/"),
    );

    assert_eq!(
        selected.map(|calendar| calendar.href.as_str()),
        Some("/cal/tasks2/")
    );
}

#[test]
fn an_invalid_explicit_calendar_request_falls_through_to_the_configured_default() {
    let store = store_with_calendars();

    let selected = store.default_calendar(
        CalendarComponent::VTodo,
        Some("/cal/readonly/"),
        Some("/cal/tasks2/"),
    );

    assert_eq!(
        selected.map(|calendar| calendar.href.as_str()),
        Some("/cal/tasks2/")
    );
}

#[tokio::test]
async fn conflict_retry_revalidates_recurring_task_completion_against_refetched_body() {
    use super::ops;
    use crate::features::calendar::domain::AppTaskStatus;

    const TASK_HREF: &str = "/cal/tasks/t1.ics";
    const INITIAL: &str = "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nBEGIN:VTODO\r\nUID:t1\r\nSUMMARY:Pay rent\r\nSTATUS:NEEDS-ACTION\r\nEND:VTODO\r\nEND:VCALENDAR\r\n";
    const REMOTE_RECURRING: &str = "BEGIN:VCALENDAR\nVERSION:2.0\nBEGIN:VTODO\nUID:t1\nSUMMARY:Pay rent\nSTATUS:NEEDS-ACTION\nRRULE:FREQ=MONTHLY\nEND:VTODO\nEND:VCALENDAR\n";

    let (server, client) = start_server().await;
    Mock::given(method("PUT"))
        .and(path(TASK_HREF))
        .respond_with(ResponseTemplate::new(412))
        .expect(1)
        .mount(&server)
        .await;
    let multiget = format!(
        "<?xml version='1.0' encoding='utf-8'?><multistatus xmlns=\"DAV:\" \
         xmlns:C=\"urn:ietf:params:xml:ns:caldav\"><response><href>{TASK_HREF}</href>\
         <propstat><prop><getetag>\"v2\"</getetag><C:calendar-data>{REMOTE_RECURRING}</C:calendar-data></prop>\
         <status>HTTP/1.1 200 OK</status></propstat></response></multistatus>"
    );
    Mock::given(method("REPORT"))
        .and(path("/cal/tasks/"))
        .respond_with(ResponseTemplate::new(207).set_body_string(multiget))
        .expect(1)
        .mount(&server)
        .await;

    let mut store = store_with_calendars();
    store
        .set_resource(TASK_HREF, "/cal/tasks/", Some("\"v1\""), INITIAL)
        .unwrap();
    let state = StoreState::new(store);

    let error = ops::update_task(
        &state,
        &client,
        "t1",
        &[TaskPatch::Status(Some(AppTaskStatus::Done))],
        None,
    )
    .await
    .expect_err("a remotely added RRULE must block completion on retry");
    assert_eq!(error.code(), "invalid-input");
}

#[tokio::test]
async fn read_only_source_collections_reject_deletes_and_moves_before_network_io() {
    use super::ops;
    use crate::features::calendar::domain::CollectionId;

    let (_server, client) = start_server().await;
    let mut store = store_with_calendars();
    store.calendars.push(calendar(
        "/cal/ro-events/",
        "Read-only events",
        CalendarComponent::VEvent,
        false,
    ));
    let raw_task = "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nBEGIN:VTODO\r\nUID:ro-task\r\nSUMMARY:Locked\r\nEND:VTODO\r\nEND:VCALENDAR\r\n";
    store
        .set_resource("/cal/readonly/ro-task.ics", "/cal/readonly/", Some("\"e\""), raw_task)
        .unwrap();
    store
        .set_resource("/cal/ro-events/ev.ics", "/cal/ro-events/", Some("\"e\""), all_day())
        .unwrap();
    let event_id = store.events().first().unwrap().id.to_string();
    let state = StoreState::new(store);

    assert_eq!(
        ops::delete_task(&state, &client, "ro-task")
            .await
            .unwrap_err()
            .code(),
        "invalid-input"
    );
    assert_eq!(
        ops::update_task(
            &state,
            &client,
            "ro-task",
            &[TaskPatch::RemoteCollectionId(Some(CollectionId::from(
                "/cal/tasks/"
            )))],
            None,
        )
        .await
        .unwrap_err()
        .code(),
        "invalid-input"
    );

    assert_eq!(
        ops::delete_event(&state, &client, &event_id, EventScope::All, None)
            .await
            .unwrap_err()
            .code(),
        "invalid-input"
    );
    assert_eq!(
        ops::update_event(
            &state,
            &client,
            &event_id,
            &[EventPatch::RemoteCollectionId(Some(CollectionId::from(
                "/cal/events/"
            )))],
            None,
        )
        .await
        .unwrap_err()
        .code(),
        "invalid-input"
    );
}

#[tokio::test]
async fn collection_mutations_bump_store_revision() {
    use std::sync::Arc;

    use crate::error::AppError;
    use crate::features::calendar::caldav::account::{
        Account, AccountProfile, AccountRegistry, AccountRepository, AccountService,
        CredentialStore, JsonAccountRepository,
    };
    use crate::features::calendar::HttpClient;

    struct StaticCredentials;
    impl CredentialStore for StaticCredentials {
        fn load(&self, _id: &str) -> Result<Option<String>, AppError> {
            Ok(Some("pw".to_string()))
        }
        fn save(&self, _id: &str, _password: &str) -> Result<(), AppError> {
            Ok(())
        }
        fn delete(&self, _id: &str) -> Result<(), AppError> {
            Ok(())
        }
    }

    let (server, _client) = start_server().await;
    Mock::given(method("PROPPATCH"))
        .and(path("/cal/tasks/"))
        .respond_with(ResponseTemplate::new(207))
        .mount(&server)
        .await;
    Mock::given(method("DELETE"))
        .and(path("/cal/tasks/"))
        .respond_with(ResponseTemplate::new(204))
        .mount(&server)
        .await;

    let store = store_with_calendars();
    let dir = tempfile::tempdir().unwrap();
    let repo = Arc::new(JsonAccountRepository::new(dir.path().to_path_buf()));
    repo.write(&AccountRegistry {
        active_id: Some("p1".to_string()),
        profiles: vec![AccountProfile {
            id: "p1".to_string(),
            account: Account {
                server_url: server.uri(),
                username: "me".to_string(),
                principal_href: "/me/".to_string(),
                home_href: "/cal/".to_string(),
                calendars: store.calendars.clone(),
            },
        }],
    })
    .unwrap();
    let service = AccountService::new(repo, Arc::new(StaticCredentials), HttpClient::new().unwrap());
    let state = StoreState::new(store);
    let before_rename = state.read(Store::revision).await;
    service
        .rename_calendar(&state, "/cal/tasks/", "Renamed")
        .await
        .unwrap();
    let after_rename = state.read(Store::revision).await;
    assert_ne!(after_rename, before_rename);

    service.delete_calendar(&state, "/cal/tasks/").await.unwrap();
    assert_ne!(state.read(Store::revision).await, after_rename);
}

#[test]
fn lookup_indexes_stay_in_sync_across_insert_update_move_remove_and_clear() {
    const TASK_A: &str = "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nBEGIN:VTODO\r\nUID:t1\r\nSUMMARY:First\r\nEND:VTODO\r\nEND:VCALENDAR\r\n";
    const TASK_B: &str = "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nBEGIN:VTODO\r\nUID:t2\r\nSUMMARY:Second\r\nEND:VTODO\r\nEND:VCALENDAR\r\n";
    const TASK_A_REPLACED: &str = "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nBEGIN:VTODO\r\nUID:t1-replaced\r\nSUMMARY:Replaced\r\nEND:VTODO\r\nEND:VCALENDAR\r\n";

    let mut store = Store::new();

    // 1. Insert recurring series with exception + tasks in two collections.
    let series_with_exc = with_exception(series());
    store
        .set_resource("/cal/events/series.ics", "/cal/events/", Some("\"e1\""), &series_with_exc)
        .unwrap();
    store
        .set_resource("/cal/tasks/t1.ics", "/cal/tasks/", Some("\"t1\""), TASK_A)
        .unwrap();
    store
        .set_resource("/cal/tasks2/t2.ics", "/cal/tasks2/", Some("\"t2\""), TASK_B)
        .unwrap();

    assert_eq!(
        store.resource_for_event("series").map(|r| r.href.as_str()),
        Some("/cal/events/series.ics")
    );
    assert_eq!(
        store
            .resource_for_event("series@2026-11-02T11:00:00")
            .map(|r| r.href.as_str()),
        Some("/cal/events/series.ics")
    );
    assert_eq!(store.task("t1").map(|t| t.title.as_str()), Some("First"));
    assert_eq!(store.task("t2").map(|t| t.title.as_str()), Some("Second"));

    // 2. Replace resource dropping the exception event -> stale exception id unindexed.
    store
        .set_resource("/cal/events/series.ics", "/cal/events/", Some("\"e2\""), series())
        .unwrap();
    assert!(store.event("series").is_some());
    assert!(store.event("series@2026-11-02T11:00:00").is_none());
    assert!(store.resource_for_event("series@2026-11-02T11:00:00").is_none());

    // 3. Replace task resource with a different UID -> old UID unindexed, new UID indexed.
    store
        .set_resource("/cal/tasks/t1.ics", "/cal/tasks/", Some("\"t1b\""), TASK_A_REPLACED)
        .unwrap();
    assert!(store.task("t1").is_none());
    assert!(store.resource_for_task("t1").is_none());
    assert_eq!(
        store.task("t1-replaced").map(|t| t.title.as_str()),
        Some("Replaced")
    );

    // 4. Move resource to a new href -> lookup resolves to the new href.
    store.remove_resource("/cal/tasks/t1.ics");
    store
        .set_resource(
            "/cal/tasks2/t1-replaced.ics",
            "/cal/tasks2/",
            Some("\"t1c\""),
            TASK_A_REPLACED,
        )
        .unwrap();
    assert_eq!(
        store.resource_for_task("t1-replaced").map(|r| r.href.as_str()),
        Some("/cal/tasks2/t1-replaced.ics")
    );

    // 5. Remove single resource -> unindexed.
    store.remove_resource("/cal/tasks2/t1-replaced.ics");
    assert!(store.task("t1-replaced").is_none());
    assert!(store.resource_for_task("t1-replaced").is_none());
    assert!(store.task("t2").is_some());

    // 6. Remove collection -> only that collection's resources are unindexed.
    store.remove_collection_resources("/cal/tasks2/");
    assert!(store.task("t2").is_none());
    assert!(store.resource_for_task("t2").is_none());
    assert!(store.event("series").is_some());

    // 7. Clear resources -> all lookup indexes are cleared.
    store.clear_resources();
    assert!(store.event("series").is_none());
    assert!(store.resource_for_event("series").is_none());
}

#[tokio::test]
async fn store_state_rwlock_allows_concurrent_readers() {
    use std::time::Duration;

    let mut store = Store::new();
    store
        .set_resource("/cal/event.ics", "/cal/", None, all_day())
        .unwrap();
    let state = StoreState::new(store);

    let first_reader = state.read_guard().await;
    let second_count = tokio::time::timeout(
        Duration::from_millis(200),
        state.read(|s| s.events().len()),
    )
    .await
    .expect("second reader must not block while another reader holds the RwLock");

    assert_eq!(first_reader.events().len(), 1);
    assert_eq!(second_count, 1);
}
