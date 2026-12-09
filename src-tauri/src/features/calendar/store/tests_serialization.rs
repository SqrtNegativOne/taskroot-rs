//! Behavioral contracts for write serialization (eliminating local create-vs-update
//! `NotFound` and concurrent-edit `412` races), parallel collection loading, and
//! active credential caching.

use std::collections::HashMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, Request, Respond, ResponseTemplate};

use crate::error::AppError;
use crate::features::calendar::caldav::account::{
    AccountService, CredentialStore, JsonAccountRepository,
};
use crate::features::calendar::caldav::client::CalDavClient;
use crate::features::calendar::caldav::model::{CalendarComponent, CalendarInfo};
use crate::features::calendar::caldav::transport::HttpClient;
use crate::features::calendar::domain::{AppTask, TaskId, TaskPatch};

use super::model::Store;
use super::ops;
use super::state::StoreState;

const TASK_COLLECTION: &str = "/cal/tasks/";

/// Stateful in-memory CalDAV mock server enforcing strict `If-Match` / `If-None-Match`
/// ETags and optional artificial latency.
struct StatefulDavServer {
    resources: Mutex<HashMap<String, (String, String)>>,
    next_version: AtomicUsize,
    conflicts: AtomicUsize,
    delay: Duration,
}

impl StatefulDavServer {
    fn new(delay: Duration) -> Arc<Self> {
        Arc::new(Self {
            resources: Mutex::new(HashMap::new()),
            next_version: AtomicUsize::new(1),
            conflicts: AtomicUsize::new(0),
            delay,
        })
    }

    fn seed(&self, href: &str, etag: &str, raw: &str) {
        self.resources
            .lock()
            .unwrap()
            .insert(href.to_string(), (etag.to_string(), raw.to_string()));
    }
}

struct DavResponder(Arc<StatefulDavServer>);

impl Respond for DavResponder {
    fn respond(&self, request: &Request) -> ResponseTemplate {
        if !self.0.delay.is_zero() {
            std::thread::sleep(self.0.delay);
        }
        let href = request.url.path().to_string();
        let mut resources = self.0.resources.lock().unwrap();
        let if_none_match = request
            .headers
            .get("if-none-match")
            .and_then(|v| v.to_str().ok());
        let if_match = request.headers.get("if-match").and_then(|v| v.to_str().ok());

        if if_none_match == Some("*") {
            if resources.contains_key(&href) {
                self.0.conflicts.fetch_add(1, Ordering::SeqCst);
                return ResponseTemplate::new(412);
            }
        } else if let Some(expected) = if_match {
            let current = resources.get(&href).map(|(etag, _)| etag.as_str());
            if current != Some(expected) {
                self.0.conflicts.fetch_add(1, Ordering::SeqCst);
                return ResponseTemplate::new(412);
            }
        }

        let ver = self.0.next_version.fetch_add(1, Ordering::SeqCst);
        let new_etag = format!("\"v{ver}\"");
        let body = String::from_utf8_lossy(&request.body).into_owned();
        resources.insert(href, (new_etag.clone(), body));
        drop(resources);
        ResponseTemplate::new(204).insert_header("etag", new_etag)
    }
}

fn task_state() -> Arc<StoreState> {
    let mut store = Store::new();
    store.set_calendars(vec![CalendarInfo {
        href: TASK_COLLECTION.to_string(),
        display_name: "Tasks".to_string(),
        component: CalendarComponent::VTodo,
        writable: true,
        ..CalendarInfo::default()
    }]);
    Arc::new(StoreState::new(store))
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

#[tokio::test]
async fn concurrent_update_after_create_waits_for_create_instead_of_not_found() {
    let server = MockServer::start().await;
    let dav = StatefulDavServer::new(Duration::from_millis(60));
    Mock::given(method("PUT"))
        .respond_with(DavResponder(Arc::clone(&dav)))
        .mount(&server)
        .await;

    let http = HttpClient::new().unwrap();
    let client = CalDavClient::new(&http, &server.uri(), "me", "pw").unwrap();
    let state = task_state();

    let task = new_task("new-1", "Draft");

    let s1 = Arc::clone(&state);
    let c1 = client.clone();
    let create_handle = tokio::spawn(async move { ops::create_task(&s1, &c1, task, None).await });

    // Give create_task a moment to enter its write lock before update_task fires.
    tokio::time::sleep(Duration::from_millis(15)).await;

    let s2 = Arc::clone(&state);
    let c2 = client.clone();
    let update_handle = tokio::spawn(async move {
        ops::update_task(
            &s2,
            &c2,
            "new-1",
            &[TaskPatch::Title("Typed Title".into())],
            None,
        )
        .await
    });

    create_handle.await.unwrap().unwrap();
    update_handle.await.unwrap().unwrap();

    assert_eq!(dav.conflicts.load(Ordering::SeqCst), 0);
    let title = state
        .read(|s| s.task("new-1").map(|t| t.title.clone()))
        .await;
    assert_eq!(title.as_deref(), Some("Typed Title"));
}

#[tokio::test]
async fn burst_of_concurrent_updates_serializes_with_zero_412_conflicts() {
    let server = MockServer::start().await;
    let dav = StatefulDavServer::new(Duration::from_millis(15));
    let href = "/cal/tasks/t1.ics";
    let initial = "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nBEGIN:VTODO\r\nUID:t1\r\nSUMMARY:Init\r\nEND:VTODO\r\nEND:VCALENDAR\r\n";
    dav.seed(href, "\"v0\"", initial);
    Mock::given(method("PUT"))
        .respond_with(DavResponder(Arc::clone(&dav)))
        .mount(&server)
        .await;

    let http = HttpClient::new().unwrap();
    let client = CalDavClient::new(&http, &server.uri(), "me", "pw").unwrap();
    let state = task_state();
    state
        .write(|s| s.set_resource(href, TASK_COLLECTION, Some("\"v0\""), initial))
        .await
        .unwrap();

    let mut handles = Vec::new();
    for priority in 1..=5u8 {
        let s = Arc::clone(&state);
        let c = client.clone();
        handles.push(tokio::spawn(async move {
            ops::update_task(
                &s,
                &c,
                "t1",
                &[TaskPatch::Title(format!("Edit {priority}"))],
                None,
            )
            .await
        }));
    }

    for handle in handles {
        handle.await.unwrap().unwrap();
    }

    assert_eq!(
        dav.conflicts.load(Ordering::SeqCst),
        0,
        "serialized local writes must never self-collide with 412"
    );
}

#[tokio::test]
async fn fetch_collections_runs_in_parallel_and_preserves_order() {
    let server = MockServer::start().await;
    let empty_report = r#"<?xml version="1.0" encoding="utf-8"?><d:multistatus xmlns:d="DAV:"/>"#;
    for col in ["/cal/a/", "/cal/b/", "/cal/c/"] {
        Mock::given(method("REPORT"))
            .and(path(col))
            .respond_with(
                ResponseTemplate::new(207)
                    .set_delay(Duration::from_millis(120))
                    .set_body_string(empty_report),
            )
            .mount(&server)
            .await;
    }

    let http = HttpClient::new().unwrap();
    let client = CalDavClient::new(&http, &server.uri(), "me", "pw").unwrap();
    let calendars = vec![
        CalendarInfo {
            href: "/cal/a/".to_string(),
            display_name: "A".to_string(),
            component: CalendarComponent::VEvent,
            writable: true,
            ..CalendarInfo::default()
        },
        CalendarInfo {
            href: "/cal/b/".to_string(),
            display_name: "B".to_string(),
            component: CalendarComponent::VTodo,
            writable: true,
            ..CalendarInfo::default()
        },
        CalendarInfo {
            href: "/cal/c/".to_string(),
            display_name: "C".to_string(),
            component: CalendarComponent::VEvent,
            writable: true,
            ..CalendarInfo::default()
        },
    ];

    let start = Instant::now();
    let fetched = ops::fetch_collections(&client, &calendars).await.unwrap();
    let elapsed = start.elapsed();

    let hrefs: Vec<&str> = fetched.iter().map(|c| c.href.as_str()).collect();
    assert_eq!(hrefs, vec!["/cal/a/", "/cal/b/", "/cal/c/"]);
    assert!(
        elapsed < Duration::from_millis(320),
        "3x120ms collections fetched in parallel should finish well under 360ms, took {elapsed:?}"
    );
}

struct CountingCredentials {
    loads: AtomicUsize,
    passwords: Mutex<HashMap<String, String>>,
}

impl CountingCredentials {
    fn new() -> Self {
        Self {
            loads: AtomicUsize::new(0),
            passwords: Mutex::new(HashMap::new()),
        }
    }
}

impl CredentialStore for CountingCredentials {
    fn load(&self, id: &str) -> Result<Option<String>, AppError> {
        self.loads.fetch_add(1, Ordering::SeqCst);
        Ok(self.passwords.lock().unwrap().get(id).cloned())
    }

    fn save(&self, id: &str, password: &str) -> Result<(), AppError> {
        self.passwords
            .lock()
            .unwrap()
            .insert(id.to_string(), password.to_string());
        Ok(())
    }

    fn delete(&self, id: &str) -> Result<(), AppError> {
        self.passwords.lock().unwrap().remove(id);
        Ok(())
    }
}

#[tokio::test]
async fn account_service_caches_active_client_and_invalidates_on_disconnect() {
    let dir = tempfile::tempdir().unwrap();
    let creds = Arc::new(CountingCredentials::new());
    let service = AccountService::new(
        Arc::new(JsonAccountRepository::new(dir.path().to_path_buf())),
        creds.clone(),
        HttpClient::new().unwrap(),
    );
    let server = MockServer::start().await;
    Mock::given(method("PROPFIND"))
        .and(path("/.well-known/caldav"))
        .respond_with(ResponseTemplate::new(207).set_body_string(
            r#"<?xml version="1.0" encoding="utf-8"?>
<d:multistatus xmlns:d="DAV:"><d:response><d:href>/</d:href><d:propstat>
<d:prop><d:current-user-principal><d:href>/me/</d:href></d:current-user-principal></d:prop>
<d:status>HTTP/1.1 200 OK</d:status></d:propstat></d:response></d:multistatus>"#,
        ))
        .mount(&server)
        .await;
    Mock::given(method("PROPFIND"))
        .and(path("/me/"))
        .respond_with(ResponseTemplate::new(207).set_body_string(
            r#"<?xml version="1.0" encoding="utf-8"?>
<d:multistatus xmlns:d="DAV:" xmlns:c="urn:ietf:params:xml:ns:caldav">
<d:response><d:href>/me/</d:href><d:propstat>
<d:prop><c:calendar-home-set><d:href>/me/home/</d:href></c:calendar-home-set></d:prop>
<d:status>HTTP/1.1 200 OK</d:status></d:propstat></d:response></d:multistatus>"#,
        ))
        .mount(&server)
        .await;
    Mock::given(method("PROPFIND"))
        .and(path("/me/home/"))
        .respond_with(ResponseTemplate::new(207).set_body_string(
            r#"<?xml version="1.0" encoding="utf-8"?><d:multistatus xmlns:d="DAV:"/>"#,
        ))
        .mount(&server)
        .await;

    let store = StoreState::new(Store::new());
    service
        .connect(&store, &server.uri(), "me", "pw")
        .await
        .unwrap();
    let loads_after_connect = creds.loads.load(Ordering::SeqCst);

    // Three consecutive client() acquisitions should hit the credential store only once.
    drop(service.client().await.unwrap());
    drop(service.client().await.unwrap());
    drop(service.client().await.unwrap());
    assert_eq!(creds.loads.load(Ordering::SeqCst), loads_after_connect + 1);

    service.disconnect(&store).await.unwrap();
    assert!(
        service.client().await.is_err(),
        "disconnect must invalidate cached client"
    );
}
