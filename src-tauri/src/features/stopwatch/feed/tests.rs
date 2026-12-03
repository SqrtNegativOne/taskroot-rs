use std::future::Future;
use std::pin::Pin;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex as StdMutex;

use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::TcpStream;

use crate::features::calendar::{AppTask, Tag};
use crate::features::stopwatch::state::{
    current_epoch_millis, StopwatchLabelSource, StopwatchPhase, StopwatchState,
};

use super::http::{request_target, stream_events_with_initial};
use super::snapshot::{FocusSample, FocusSnapshot};
use super::*;

struct FakeProvider {
    state: StdMutex<StopwatchState>,
    reads: AtomicUsize,
}

impl FakeProvider {
    fn new(state: StopwatchState) -> Arc<Self> {
        Arc::new(Self {
            state: StdMutex::new(state),
            reads: AtomicUsize::new(0),
        })
    }

    fn set_state(&self, next: StopwatchState) {
        *self.state.lock().unwrap() = next;
    }

    fn read_count(&self) -> usize {
        self.reads.load(Ordering::SeqCst)
    }
}

impl SnapshotProvider for FakeProvider {
    fn read(&self) -> Pin<Box<dyn Future<Output = FocusSample> + Send + '_>> {
        self.reads.fetch_add(1, Ordering::SeqCst);
        let state = self.state.lock().unwrap().clone();
        let now_ms = current_epoch_millis().unwrap_or_default();
        let snapshot = FocusSnapshot::from_state(&state, None, None, now_ms);
        Box::pin(async move {
            FocusSample {
                snapshot,
                paused_until: state.paused_until,
                now_ms,
            }
        })
    }
}

fn running_state() -> StopwatchState {
    StopwatchState {
        phase: StopwatchPhase::Running,
        work_running_since: Some(1_000),
        task_id: Some("task-1".to_string()),
        label: Some("stale label".to_string()),
        label_source: StopwatchLabelSource::Task,
        ..StopwatchState::default()
    }
}

fn task() -> AppTask {
    AppTask {
        id: "task-1".into(),
        title: "Learn Python".into(),
        status: None,
        priority: None,
        tags: Some(vec![Tag {
            id: "tag-1".into(),
            name: "learning".into(),
            color: None,
        }]),
        parent_task: None,
        dependencies: None,
        est: None,
        time_spent: None,
        added: None,
        remote_id: None,
        remote_collection_id: Some("/lists/1/".into()),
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

async fn connect_sse(addr: SocketAddr) -> BufReader<TcpStream> {
    let mut stream = TcpStream::connect(addr).await.unwrap();
    stream
        .write_all(b"GET /focus/events HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n")
        .await
        .unwrap();
    let mut reader = BufReader::new(stream);
    let mut line = String::new();
    loop {
        line.clear();
        reader.read_line(&mut line).await.unwrap();
        if line == "\r\n" || line.is_empty() {
            break;
        }
    }
    reader
}

async fn read_sse_event(reader: &mut BufReader<TcpStream>) -> FocusSnapshot {
    let mut data_line: Option<String> = None;
    let mut line = String::new();
    loop {
        line.clear();
        let n = tokio::time::timeout(Duration::from_secs(2), reader.read_line(&mut line))
            .await
            .expect("timed out waiting for SSE event")
            .unwrap();
        assert!(n > 0, "SSE stream closed before event completed");
        if line == "\n" || line == "\r\n" {
            if let Some(json) = data_line.take() {
                return serde_json::from_str(&json).unwrap();
            }
            continue;
        }
        if let Some(rest) = line.strip_prefix("data: ") {
            data_line = Some(rest.trim().to_string());
        }
    }
}

#[test]
fn snapshot_prefers_the_live_task_title_and_tags() {
    let state = running_state();
    let task = task();

    let snapshot = FocusSnapshot::from_state(&state, Some(&task), Some("Tasks".to_string()), 2_000);

    assert_eq!(snapshot.task_id.as_deref(), Some("task-1"));
    assert_eq!(snapshot.title.as_deref(), Some("Learn Python"));
    assert_eq!(snapshot.label.as_deref(), Some("stale label"));
    assert_eq!(snapshot.tags, vec!["learning".to_string()]);
    assert_eq!(snapshot.list.as_deref(), Some("Tasks"));
    assert!(snapshot.active);
}

#[test]
fn snapshot_falls_back_to_the_label_when_the_task_is_missing() {
    let snapshot = FocusSnapshot::from_state(&running_state(), None, None, 2_000);

    assert_eq!(snapshot.title.as_deref(), Some("stale label"));
    assert_eq!(snapshot.tags, Vec::<String>::new());
    assert!(snapshot.list.is_none());
}

#[test]
fn a_break_or_pause_is_not_active() {
    let mut state = running_state();
    state.phase = StopwatchPhase::Breaking;
    assert!(!FocusSnapshot::from_state(&state, None, None, 2_000).active);

    let mut paused = running_state();
    paused.paused_until = Some(3_000);
    assert!(!FocusSnapshot::from_state(&paused, None, None, 2_000).active);
    assert!(FocusSnapshot::from_state(&paused, None, None, 3_001).active);
}

#[test]
fn request_target_ignores_the_query_and_the_rest_of_the_head() {
    assert_eq!(
        request_target("GET /focus?verbose=1 HTTP/1.1\r\nHost: localhost\r\n\r\n"),
        Some(("GET", "/focus"))
    );
    assert_eq!(
        request_target("GET /focus/events HTTP/1.1\r\n\r\n"),
        Some(("GET", "/focus/events"))
    );
    assert_eq!(request_target("nonsense"), None);
}

#[tokio::test]
async fn sse_stream_does_not_duplicate_unchanged_initial_snapshot() {
    let (tx, rx) = watch::channel(String::new());
    let (_shutdown_tx, shutdown_rx) = watch::channel(false);
    let initial = r#"{"phase":"paused","active":false}"#.to_string();
    tx.send(initial.clone()).unwrap();

    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
    let addr = listener.local_addr().unwrap();
    let server = tokio::spawn(async move {
        let (mut socket, _) = listener.accept().await.unwrap();
        let _ = stream_events_with_initial(&mut socket, &initial, rx, shutdown_rx).await;
    });

    let mut client = TcpStream::connect(addr).await.unwrap();
    drop(tx);
    let mut received = String::new();
    client.read_to_string(&mut received).await.unwrap();
    server.await.unwrap();

    assert_eq!(
        received.matches("event: focus\n").count(),
        1,
        "initial SSE snapshot must not be sent twice: {received:?}"
    );
}

#[tokio::test]
async fn notify_changed_pushes_immediately_without_idle_polling() {
    let provider = FakeProvider::new(StopwatchState::default());
    let controller = FocusFeedController::with_provider(provider.clone());
    let addr = controller.start(0).await.unwrap();

    // Idle with no SSE clients must never poll the provider.
    tokio::time::sleep(Duration::from_millis(80)).await;
    assert_eq!(provider.read_count(), 0);

    let mut reader = connect_sse(addr).await;
    let first = read_sse_event(&mut reader).await;
    assert!(!first.active);

    // No duplicate event is emitted while idle.
    let mut extra = String::new();
    let idle_read = tokio::time::timeout(Duration::from_millis(80), reader.read_line(&mut extra)).await;
    assert!(idle_read.is_err(), "expected idle stream, got {extra:?}");

    // Mutate state and signal immediately -> pushed right away.
    provider.set_state(running_state());
    controller.notify_changed();
    let updated = read_sse_event(&mut reader).await;
    assert!(updated.active);
    assert_eq!(updated.task_id.as_deref(), Some("task-1"));

    controller.stop().await;
}

#[tokio::test]
async fn timed_pause_expiry_triggers_one_shot_sse_publish() {
    let now = current_epoch_millis().unwrap();
    let mut state = running_state();
    state.paused_until = Some(now.saturating_add(120));

    let provider = FakeProvider::new(state);
    let controller = FocusFeedController::with_provider(provider);
    let addr = controller.start(0).await.unwrap();

    let mut reader = connect_sse(addr).await;
    let initial = read_sse_event(&mut reader).await;
    assert!(!initial.active, "should start inactive during timed pause");

    // Without calling notify_changed again, the one-shot timer publishes active=true once pause expires.
    let resumed = read_sse_event(&mut reader).await;
    assert!(resumed.active, "should publish active=true when paused_until elapses");

    controller.stop().await;
}

#[tokio::test]
async fn stop_and_reconfigure_teardown_and_rebind_live() {
    let provider = FakeProvider::new(running_state());
    let controller = FocusFeedController::with_provider(provider);

    let first_addr = controller.reconfigure(true, 0).await.unwrap().unwrap();
    assert_eq!(controller.local_addr().await, Some(first_addr));

    // Stopping tears down the listener so connections fail.
    controller.stop().await;
    assert_eq!(controller.local_addr().await, None);
    assert!(TcpStream::connect(first_addr).await.is_err());

    // Reconfiguring live binds a new port and serves `/health`.
    let second_addr = controller.reconfigure(true, 0).await.unwrap().unwrap();
    assert_eq!(controller.local_addr().await, Some(second_addr));

    let mut client = TcpStream::connect(second_addr).await.unwrap();
    client
        .write_all(b"GET /health HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n")
        .await
        .unwrap();
    let mut response = String::new();
    client.read_to_string(&mut response).await.unwrap();
    assert!(response.contains(r#"{"ok":true}"#), "{response}");

    // Disabling via reconfigure stops the listener again.
    assert_eq!(controller.reconfigure(false, 0).await.unwrap(), None);
    assert!(TcpStream::connect(second_addr).await.is_err());
}
