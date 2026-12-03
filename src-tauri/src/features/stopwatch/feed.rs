//! A localhost HTTP feed for the current focus task.
//!
//! Other applications (for example a distraction blocker) can read the task the
//! user is tracking without talking to Tauri. The feed is opt-in and bound to
//! `127.0.0.1` only. `GET /focus` returns one JSON snapshot; `GET /focus/events`
//! is a server-sent-events stream pushed on change (zero busy-polling).

mod http;
mod snapshot;

use std::io;
use std::net::{Ipv4Addr, SocketAddr};
use std::sync::Arc;
use std::time::Duration;

use tokio::net::TcpListener;
use tokio::sync::{watch, Mutex, Notify};
use tokio::task::JoinHandle;
use tokio::time::Instant;

use snapshot::{AppSnapshotProvider, SnapshotProvider};

const MIN_PORT: u16 = 1024;

struct RunningFeed {
    configured_port: u16,
    addr: SocketAddr,
    shutdown: watch::Sender<bool>,
    accept_task: JoinHandle<()>,
    publish_task: JoinHandle<()>,
}

impl Drop for RunningFeed {
    fn drop(&mut self) {
        let _ = self.shutdown.send(true);
        self.accept_task.abort();
        self.publish_task.abort();
    }
}

/// Cancellable, event-driven controller for the localhost focus feed.
///
/// Publishes snapshots only when woken by [`Self::notify_changed`] or when an
/// active timed pause expires via a single one-shot timer.
pub struct FocusFeedController {
    provider: Arc<dyn SnapshotProvider>,
    changed: Arc<Notify>,
    running: Mutex<Option<RunningFeed>>,
}

impl FocusFeedController {
    #[must_use]
    pub fn new(app: tauri::AppHandle) -> Self {
        Self::with_provider(Arc::new(AppSnapshotProvider(app)))
    }

    fn with_provider(provider: Arc<dyn SnapshotProvider>) -> Self {
        Self {
            provider,
            changed: Arc::new(Notify::new()),
            running: Mutex::new(None),
        }
    }

    /// Wake the publisher to broadcast an updated snapshot if any SSE clients
    /// are connected.
    #[allow(dead_code)] // Wired into live state/IPC events in Wave 5.
    pub fn notify_changed(&self) {
        self.changed.notify_one();
    }

    /// Currently bound loopback address, when the feed is running.
    #[allow(dead_code)] // Exposed for Wave 5 diagnostics and tests.
    pub async fn local_addr(&self) -> Option<SocketAddr> {
        self.running.lock().await.as_ref().map(|run| run.addr)
    }

    /// Bind and start the focus feed on `127.0.0.1:port` (`0` selects an
    /// ephemeral port for tests; privileged ports `1..1024` are rejected).
    ///
    /// # Errors
    ///
    /// Returns [`io::Error`] if `port` is privileged or binding fails.
    pub async fn start(&self, port: u16) -> io::Result<SocketAddr> {
        if port != 0 && port < MIN_PORT {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                format!("Focus feed port {port} is below {MIN_PORT}"),
            ));
        }

        let mut guard = self.running.lock().await;
        if let Some(existing) = guard.take() {
            stop_running(existing).await;
        }

        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, port)).await?;
        let addr = listener.local_addr()?;
        eprintln!("Focus feed listening on http://{addr}/focus");

        let (shutdown_tx, shutdown_rx) = watch::channel(false);
        let (updates_tx, _) = watch::channel(String::new());
        let updates_tx = Arc::new(updates_tx);

        let publish_task = tokio::spawn(publish_loop(
            Arc::clone(&self.provider),
            Arc::clone(&self.changed),
            Arc::clone(&updates_tx),
            shutdown_rx.clone(),
        ));
        let accept_task = tokio::spawn(accept_loop(
            listener,
            Arc::clone(&self.provider),
            Arc::clone(&self.changed),
            updates_tx,
            shutdown_rx,
        ));

        *guard = Some(RunningFeed {
            configured_port: port,
            addr,
            shutdown: shutdown_tx,
            accept_task,
            publish_task,
        });
        drop(guard);
        Ok(addr)
    }

    /// Stop the listener, publisher, and active SSE streams cleanly.
    pub async fn stop(&self) {
        let existing = self.running.lock().await.take();
        if let Some(running) = existing {
            stop_running(running).await;
        }
    }

    /// Apply live enabled/port settings without restarting the process.
    ///
    /// # Errors
    ///
    /// Returns [`io::Error`] if enabling/rebinding fails.
    pub async fn reconfigure(&self, enabled: bool, port: u16) -> io::Result<Option<SocketAddr>> {
        if !enabled {
            self.stop().await;
            return Ok(None);
        }
        if port != 0 {
            let guard = self.running.lock().await;
            if let Some(running) = guard.as_ref() {
                if running.configured_port == port {
                    return Ok(Some(running.addr));
                }
            }
        }
        self.start(port).await.map(Some)
    }
}

/// Start the feed on `port`, unless the configured port is unusable.
pub fn start(app: tauri::AppHandle, port: i32) {
    let Ok(port) = u16::try_from(port) else {
        eprintln!("Focus feed disabled: port {port} is out of range");
        return;
    };
    if port < MIN_PORT {
        eprintln!("Focus feed disabled: port {port} is below {MIN_PORT}");
        return;
    }
    let controller = FocusFeedController::new(app);
    tauri::async_runtime::spawn(async move {
        if let Err(error) = controller.reconfigure(true, port).await {
            eprintln!("Focus feed stopped: {error}");
            return;
        }
        std::future::pending::<()>().await;
    });
}

async fn stop_running(mut running: RunningFeed) {
    let _ = running.shutdown.send(true);
    let _ = (&mut running.accept_task).await;
    let _ = (&mut running.publish_task).await;
}

async fn accept_loop(
    listener: TcpListener,
    provider: Arc<dyn SnapshotProvider>,
    changed: Arc<Notify>,
    updates_tx: Arc<watch::Sender<String>>,
    mut shutdown: watch::Receiver<bool>,
) {
    loop {
        tokio::select! {
            biased;
            () = wait_shutdown(&mut shutdown) => break,
            accepted = listener.accept() => {
                let Ok((socket, _)) = accepted else {
                    break;
                };
                let provider = Arc::clone(&provider);
                let changed = Arc::clone(&changed);
                let updates_tx = Arc::clone(&updates_tx);
                let conn_shutdown = shutdown.clone();
                tokio::spawn(async move {
                    http::handle_connection(socket, &provider, &changed, &updates_tx, conn_shutdown).await;
                });
            }
        }
    }
}

async fn publish_loop(
    provider: Arc<dyn SnapshotProvider>,
    changed: Arc<Notify>,
    updates_tx: Arc<watch::Sender<String>>,
    mut shutdown: watch::Receiver<bool>,
) {
    let mut last = String::new();
    let mut pause_deadline: Option<Instant> = None;

    loop {
        if !wait_for_trigger(&changed, pause_deadline, &mut shutdown).await {
            break;
        }
        if updates_tx.receiver_count() == 0 {
            pause_deadline = None;
            continue;
        }
        let sample = provider.read().await;
        pause_deadline = next_pause_deadline(sample.paused_until, sample.now_ms);
        let json = serde_json::to_string(&sample.snapshot).unwrap_or_default();
        if json != last {
            last.clone_from(&json);
            let _ = updates_tx.send(json);
        }
    }
}

async fn wait_for_trigger(
    changed: &Notify,
    deadline: Option<Instant>,
    shutdown: &mut watch::Receiver<bool>,
) -> bool {
    match deadline {
        Some(at) => {
            tokio::select! {
                biased;
                () = wait_shutdown(shutdown) => false,
                () = changed.notified() => true,
                () = tokio::time::sleep_until(at) => true,
            }
        }
        None => {
            tokio::select! {
                biased;
                () = wait_shutdown(shutdown) => false,
                () = changed.notified() => true,
            }
        }
    }
}

async fn wait_shutdown(shutdown: &mut watch::Receiver<bool>) {
    if *shutdown.borrow() {
        return;
    }
    while shutdown.changed().await.is_ok() {
        if *shutdown.borrow() {
            return;
        }
    }
}

fn next_pause_deadline(paused_until: Option<u64>, now_ms: u64) -> Option<Instant> {
    let until = paused_until.filter(|&target| target > now_ms)?;
    let wait_ms = until.saturating_sub(now_ms).saturating_add(1);
    Instant::now().checked_add(Duration::from_millis(wait_ms))
}

#[cfg(test)]
mod tests;
