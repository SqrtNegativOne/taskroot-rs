//! Localhost HTTP and Server-Sent Events transport for the focus feed.

use std::io;
use std::sync::Arc;
use std::time::Duration;

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::sync::{watch, Notify};

use super::{wait_shutdown, SnapshotProvider};

const KEEPALIVE_INTERVAL: Duration = Duration::from_secs(15);
const READ_TIMEOUT: Duration = Duration::from_secs(5);
const MAX_REQUEST_BYTES: usize = 8 * 1024;

pub(super) async fn handle_connection(
    mut socket: TcpStream,
    provider: &Arc<dyn SnapshotProvider>,
    changed: &Arc<Notify>,
    updates_tx: &Arc<watch::Sender<String>>,
    shutdown: watch::Receiver<bool>,
) {
    let Ok(head) = read_request(&mut socket).await else {
        return;
    };
    let Some((method, path)) = request_target(&head) else {
        let _ = respond_json(&mut socket, "400 Bad Request", r#"{"error":"bad request"}"#).await;
        return;
    };

    match (method, path) {
        ("GET", "/focus") => {
            let sample = provider.read().await;
            let json = serde_json::to_string(&sample.snapshot).unwrap_or_default();
            let _ = respond_json(&mut socket, "200 OK", &json).await;
        }
        ("GET", "/focus/events") => {
            let _ = stream_events(&mut socket, provider, changed, updates_tx, shutdown).await;
        }
        ("GET", "/health") => {
            let _ = respond_json(&mut socket, "200 OK", r#"{"ok":true}"#).await;
        }
        _ => {
            let _ = respond_json(&mut socket, "404 Not Found", r#"{"error":"not found"}"#).await;
        }
    }
}

async fn read_request(socket: &mut TcpStream) -> io::Result<String> {
    let mut buffer = Vec::with_capacity(1024);
    let mut chunk = [0_u8; 1024];
    loop {
        let read = tokio::time::timeout(READ_TIMEOUT, socket.read(&mut chunk))
            .await
            .map_err(|_| io::Error::new(io::ErrorKind::TimedOut, "request timed out"))??;
        if read == 0 {
            break;
        }
        let bytes = chunk
            .get(..read)
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "invalid read length"))?;
        buffer.extend_from_slice(bytes);
        if buffer.windows(4).any(|window| window == b"\r\n\r\n")
            || buffer.len() >= MAX_REQUEST_BYTES
        {
            break;
        }
    }
    Ok(String::from_utf8_lossy(&buffer).into_owned())
}

pub(super) fn request_target(head: &str) -> Option<(&str, &str)> {
    let mut parts = head.lines().next()?.split_whitespace();
    let method = parts.next()?;
    let target = parts.next()?;
    let path = target.split('?').next()?;
    Some((method, path))
}

async fn respond_json(socket: &mut TcpStream, status: &str, body: &str) -> io::Result<()> {
    let header = format!(
        "HTTP/1.1 {status}\r\nContent-Type: application/json; charset=utf-8\r\nContent-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n",
        body.len()
    );
    socket.write_all(header.as_bytes()).await?;
    socket.write_all(body.as_bytes()).await?;
    socket.flush().await
}

async fn stream_events(
    socket: &mut TcpStream,
    provider: &Arc<dyn SnapshotProvider>,
    changed: &Arc<Notify>,
    updates_tx: &Arc<watch::Sender<String>>,
    shutdown: watch::Receiver<bool>,
) -> io::Result<()> {
    let mut updates = updates_tx.subscribe();
    let _ = updates.borrow_and_update();
    let sample = provider.read().await;
    let initial = serde_json::to_string(&sample.snapshot).unwrap_or_default();
    // Wake the publisher so an already-active timed pause arms its one-shot timer.
    changed.notify_one();
    stream_events_with_initial(socket, &initial, updates, shutdown).await
}

pub(super) async fn stream_events_with_initial(
    socket: &mut TcpStream,
    initial: &str,
    mut updates: watch::Receiver<String>,
    mut shutdown: watch::Receiver<bool>,
) -> io::Result<()> {
    socket
        .write_all(
            b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nCache-Control: no-store\r\nConnection: keep-alive\r\n\r\n",
        )
        .await?;

    let mut last_sent = initial.to_string();
    send_event(socket, &last_sent).await?;
    let current = updates.borrow_and_update().clone();
    if !current.is_empty() && current != last_sent {
        send_event(socket, &current).await?;
        last_sent = current;
    }

    let mut keepalive = tokio::time::interval(KEEPALIVE_INTERVAL);
    keepalive.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    keepalive.tick().await;
    loop {
        tokio::select! {
            biased;
            () = wait_shutdown(&mut shutdown) => break,
            changed = updates.changed() => {
                if changed.is_err() {
                    break;
                }
                let json = updates.borrow_and_update().clone();
                if !json.is_empty() && json != last_sent {
                    send_event(socket, &json).await?;
                    last_sent = json;
                }
            }
            _ = keepalive.tick() => {
                socket.write_all(b": keepalive\n\n").await?;
                socket.flush().await?;
            }
        }
    }
    Ok(())
}

async fn send_event(socket: &mut TcpStream, json: &str) -> io::Result<()> {
    socket.write_all(b"event: focus\ndata: ").await?;
    socket.write_all(json.as_bytes()).await?;
    socket.write_all(b"\n\n").await?;
    socket.flush().await
}
