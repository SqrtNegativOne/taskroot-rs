//! Behavioral tests for session Undo/Redo across tasks, events, recurring
//! scopes, compound operations (`convert_event_to_task`, `rename_tag`),
//! calendar metadata, coalescing, and external-edit conflict safety.

use std::collections::HashMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use wiremock::matchers::any;
use wiremock::{Mock, MockServer, Request, Respond, ResponseTemplate};

use crate::features::calendar::caldav::client::CalDavClient;
use crate::features::calendar::caldav::model::{CalendarComponent, CalendarInfo};
use crate::features::calendar::caldav::transport::HttpClient;
use crate::features::calendar::domain::{
    AppEvent, AppTask, CalendarDateTime, CollectionId, EventId, EventPatch, EventScope, Tag,
    TaskId, TaskPatch,
};
use crate::features::calendar::store::{ops, Store, StoreState};

use super::{redo, undo, UndoTarget};

const TASKS_A: &str = "/cal/tasks/";
const TASKS_B: &str = "/cal/work/";
const EVENTS_A: &str = "/cal/events/";

struct MemoryCalDav {
    resources: Mutex<HashMap<String, (String, String)>>,
    next_etag: AtomicUsize,
}

impl MemoryCalDav {
    fn new() -> Arc<Self> {
        Arc::new(Self {
            resources: Mutex::new(HashMap::new()),
            next_etag: AtomicUsize::new(1),
        })
    }

    fn seed(&self, href: &str, etag: &str, raw: &str) {
        self.resources
            .lock()
            .unwrap()
            .insert(href.to_string(), (etag.to_string(), raw.to_string()));
    }

    fn raw(&self, href: &str) -> Option<String> {
        self.resources
            .lock()
            .unwrap()
            .get(href)
            .map(|(_, body)| body.clone())
    }
}

struct MemoryResponder(Arc<MemoryCalDav>);

impl Respond for MemoryResponder {
    fn respond(&self, request: &Request) -> ResponseTemplate {
        let href = request.url.path().to_string();
        let method = request.method.as_str();
        let mut map = self.0.resources.lock().unwrap();
        let if_match = request.headers.get("if-match").and_then(|v| v.to_str().ok());
        let if_none_match = request
            .headers
            .get("if-none-match")
            .and_then(|v| v.to_str().ok());

        match method {
            "PUT" => {
                if if_none_match == Some("*") && map.contains_key(&href) {
                    return ResponseTemplate::new(412);
                }
                if let Some(expected) = if_match {
                    let current = map.get(&href).map(|(e, _)| e.as_str());
                    if current != Some(expected) {
                        return ResponseTemplate::new(412);
                    }
                }
                let v = self.0.next_etag.fetch_add(1, Ordering::SeqCst);
                let etag = format!("\"e{v}\"");
                let body = String::from_utf8_lossy(&request.body).into_owned();
                map.insert(href, (etag.clone(), body));
                drop(map);
                ResponseTemplate::new(204).insert_header("etag", etag)
            }
            "DELETE" => {
                if let Some(expected) = if_match {
                    let current = map.get(&href).map(|(e, _)| e.as_str());
                    if current != Some(expected) {
                        return ResponseTemplate::new(412);
                    }
                }
                map.remove(&href);
                drop(map);
                ResponseTemplate::new(204)
            }
            "PROPPATCH" => {
                drop(map);
                ResponseTemplate::new(204)
            }
            _ => {
                drop(map);
                ResponseTemplate::new(405)
            }
        }
    }
}

async fn setup() -> (Arc<MemoryCalDav>, CalDavClient, StoreState) {
    let server = MockServer::start().await;
    let dav = MemoryCalDav::new();
    Mock::given(any())
        .respond_with(MemoryResponder(Arc::clone(&dav)))
        .mount(&server)
        .await;
    let http = HttpClient::new().unwrap();
    let client = CalDavClient::new(&http, &server.uri(), "me", "pw").unwrap();

    let mut store = Store::new();
    store.set_calendars(vec![
        CalendarInfo {
            href: TASKS_A.to_string(),
            display_name: "Tasks".to_string(),
            component: CalendarComponent::VTodo,
            writable: true,
            ..CalendarInfo::default()
        },
        CalendarInfo {
            href: TASKS_B.to_string(),
            display_name: "Work".to_string(),
            component: CalendarComponent::VTodo,
            writable: true,
            ..CalendarInfo::default()
        },
        CalendarInfo {
            href: EVENTS_A.to_string(),
            display_name: "Events".to_string(),
            component: CalendarComponent::VEvent,
            writable: true,
            ..CalendarInfo::default()
        },
    ]);
    (dav, client, StoreState::new(store))
}

fn new_task(id: &str, title: &str) -> AppTask {
    AppTask {
        id: TaskId::from(id),
        title: title.to_string(),
        status: None,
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
    }
}

fn new_event(id: &str, title: &str, start: &str, end: &str) -> AppEvent {
    AppEvent {
        id: EventId::from(id),
        remote_id: None,
        remote_collection_id: None,
        task_id: None,
        title: title.to_string(),
        description: None,
        priority: None,
        tags: None,
        start_time: start.parse::<CalendarDateTime>().unwrap(),
        end_time: end.parse::<CalendarDateTime>().unwrap(),
        rrule: None,
        exdates: None,
        recurring_event_id: None,
        original_start_time: None,
        status: None,
        updated_at: None,
        added: None,
        color: None,
        etag: None,
        is_all_day: Some(false),
        timezone: None,
    }
}

#[tokio::test]
async fn task_create_update_move_delete_round_trip_undo_and_redo() {
    let (dav, client, state) = setup().await;

    let task = new_task("t1", "Buy milk");
    ops::create_task(&state, &client, task, None).await.unwrap();
    assert!(state.undo_state().can_undo);

    // Move task to Work list
    ops::update_task(
        &state,
        &client,
        "t1",
        &[TaskPatch::RemoteCollectionId(Some(CollectionId::from(
            TASKS_B,
        )))],
        None,
    )
    .await
    .unwrap();
    assert!(dav.raw("/cal/work/t1.ics").is_some());
    assert!(dav.raw("/cal/tasks/t1.ics").is_none());

    // Delete task
    ops::delete_task(&state, &client, "t1").await.unwrap();
    assert!(dav.raw("/cal/work/t1.ics").is_none());
    assert!(state.read(|s| s.task("t1").is_none()).await);

    // Undo delete -> restored in Work list
    let undone_delete = undo(&state, UndoTarget::Client(&client))
        .await
        .unwrap()
        .unwrap();
    assert!(undone_delete.tasks);
    assert!(dav.raw("/cal/work/t1.ics").is_some());
    assert!(state.read(|s| s.task("t1").is_some()).await);

    // Undo move -> moved back to Tasks list
    undo(&state, UndoTarget::Client(&client)).await.unwrap();
    assert!(dav.raw("/cal/tasks/t1.ics").is_some());
    assert!(dav.raw("/cal/work/t1.ics").is_none());

    // Undo create -> deleted completely
    undo(&state, UndoTarget::Client(&client)).await.unwrap();
    assert!(dav.raw("/cal/tasks/t1.ics").is_none());
    assert!(!state.undo_state().can_undo);
    assert!(state.undo_state().can_redo);

    // Redo create -> move -> delete
    redo(&state, UndoTarget::Client(&client)).await.unwrap();
    assert!(dav.raw("/cal/tasks/t1.ics").is_some());
    redo(&state, UndoTarget::Client(&client)).await.unwrap();
    assert!(dav.raw("/cal/work/t1.ics").is_some());
    redo(&state, UndoTarget::Client(&client)).await.unwrap();
    assert!(dav.raw("/cal/work/t1.ics").is_none());
}

#[tokio::test]
async fn deleting_recurring_series_with_unmodelled_ics_restores_byte_for_byte() {
    const HREF: &str = "/cal/events/series.ics";
    const RAW: &str = concat!(
        "BEGIN:VCALENDAR\r\n",
        "VERSION:2.0\r\n",
        "PRODID:-//Test//EN\r\n",
        "BEGIN:VEVENT\r\n",
        "UID:series\r\n",
        "SUMMARY:Standup\r\n",
        "X-CUSTOM-KEEP:preserve-me\r\n",
        "DTSTART:20261019T090000Z\r\n",
        "DTEND:20261019T093000Z\r\n",
        "RRULE:FREQ=DAILY\r\n",
        "END:VEVENT\r\n",
        "BEGIN:VEVENT\r\n",
        "UID:series\r\n",
        "RECURRENCE-ID:20261020T090000Z\r\n",
        "SUMMARY:Moved Standup\r\n",
        "DTSTART:20261020T100000Z\r\n",
        "DTEND:20261020T103000Z\r\n",
        "END:VEVENT\r\n",
        "END:VCALENDAR\r\n",
    );
    let (dav, client, state) = setup().await;
    dav.seed(HREF, "\"v1\"", RAW);
    state
        .write(|s| s.set_resource(HREF, EVENTS_A, Some("\"v1\""), RAW))
        .await
        .unwrap();

    ops::delete_event(&state, &client, "series", EventScope::All, None)
        .await
        .unwrap();
    assert!(dav.raw(HREF).is_none());

    undo(&state, UndoTarget::Client(&client)).await.unwrap();
    assert_eq!(dav.raw(HREF).as_deref(), Some(RAW));
    assert_eq!(
        state.read(|s| s.events().len()).await,
        2,
        "master and exception must both return on undo"
    );
}

#[tokio::test]
async fn convert_event_to_task_and_rename_tag_undo_atomically_in_one_step() {
    let (dav, client, state) = setup().await;

    let mut ev = new_event("ev-1", "Review PR", "2026-10-19T10:00:00Z", "2026-10-19T11:00:00Z");
    ev.tags = Some(vec![Tag {
        id: "work".into(),
        name: "work".into(),
        color: None,
    }]);
    ops::create_event(&state, &client, ev, None).await.unwrap();

    let mut t1 = new_task("t-1", "Write tests");
    t1.tags = Some(vec![Tag {
        id: "work".into(),
        name: "work".into(),
        color: None,
    }]);
    ops::create_task(&state, &client, t1, None).await.unwrap();

    // Rename tag across both task and event -> ONE undo step
    ops::rename_tag(&state, &client, "work", "eng")
        .await
        .unwrap();
    undo(&state, UndoTarget::Client(&client)).await.unwrap();
    let task_tags = state.read(|s| s.task("t-1").unwrap().tags.clone()).await;
    let event_tags = state.read(|s| s.event("ev-1").unwrap().tags.clone()).await;
    assert_eq!(task_tags.unwrap()[0].name, "work");
    assert_eq!(event_tags.unwrap()[0].name, "work");

    // Convert event to task -> ONE undo step
    let converted = new_task("t-converted", "Review PR");
    ops::convert_event_to_task(
        &state,
        &client,
        "ev-1",
        EventScope::All,
        None,
        converted,
        None,
    )
    .await
    .unwrap();
    assert!(dav.raw("/cal/tasks/t-converted.ics").is_some());
    assert!(dav.raw("/cal/events/ev-1.ics").is_none());

    let undone = undo(&state, UndoTarget::Client(&client))
        .await
        .unwrap()
        .unwrap();
    assert!(undone.tasks && undone.events);
    assert!(dav.raw("/cal/tasks/t-converted.ics").is_none());
    assert!(dav.raw("/cal/events/ev-1.ics").is_some());
}

#[tokio::test]
async fn rapid_updates_coalesce_and_external_edit_blocks_undo_safely() {
    const HREF: &str = "/cal/tasks/t1.ics";
    const INITIAL: &str = "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nBEGIN:VTODO\r\nUID:t1\r\nSUMMARY:Start\r\nEND:VTODO\r\nEND:VCALENDAR\r\n";
    let (dav, client, state) = setup().await;
    dav.seed(HREF, "\"v0\"", INITIAL);
    state
        .write(|s| s.set_resource(HREF, TASKS_A, Some("\"v0\""), INITIAL))
        .await
        .unwrap();

    ops::update_task(&state, &client, "t1", &[TaskPatch::Title("Step 1".into())], None)
        .await
        .unwrap();
    ops::update_task(&state, &client, "t1", &[TaskPatch::Title("Step 2".into())], None)
        .await
        .unwrap();

    // Coalesced: one undo reverts directly back to "Start"
    undo(&state, UndoTarget::Client(&client)).await.unwrap();
    assert_eq!(
        state.read(|s| s.task("t1").unwrap().title.clone()).await,
        "Start"
    );

    // Redo back to "Step 2"
    redo(&state, UndoTarget::Client(&client)).await.unwrap();
    assert_eq!(
        state.read(|s| s.task("t1").unwrap().title.clone()).await,
        "Step 2"
    );

    // Background unrecorded write (like stopwatch credit) updates ETag without polluting stack
    let undo_label_before = state.undo_state().undo_label;
    ops::update_task_unrecorded(&state, &client, "t1", &[TaskPatch::TimeSpent(Some(60))], None)
        .await
        .unwrap();
    assert_eq!(state.undo_state().undo_label, undo_label_before);

    // Undo now detects the ETag changed and returns Conflict without losing history
    let err = undo(&state, UndoTarget::Client(&client))
        .await
        .unwrap_err();
    assert_eq!(err.code(), "conflict");
    assert!(state.undo_state().can_undo);
}

#[tokio::test]
async fn event_update_coalesces_and_calendar_prune_drops_deleted_collection_history() {
    const HREF: &str = "/cal/events/e1.ics";
    const RAW: &str = "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nBEGIN:VEVENT\r\nUID:e1\r\nSUMMARY:A\r\nDTSTART:20261019T090000Z\r\nDTEND:20261019T100000Z\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";
    let (dav, client, state) = setup().await;
    dav.seed(HREF, "\"v0\"", RAW);
    state
        .write(|s| s.set_resource(HREF, EVENTS_A, Some("\"v0\""), RAW))
        .await
        .unwrap();

    ops::update_event(
        &state,
        &client,
        "e1",
        &[EventPatch::Title("B".into())],
        None,
    )
    .await
    .unwrap();
    assert!(state.undo_state().can_undo);

    state.prune_history_collection(EVENTS_A);
    assert!(!state.undo_state().can_undo);
}
