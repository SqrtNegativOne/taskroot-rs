//! Lightweight timing diagnostics for startup, CalDAV I/O, and slow queries.
//!
//! Writes timestamped lines to stderr and (once initialized by `bootstrap`) to
//! `<data_dir>/perf.log` (auto-rotated when exceeding 256 KiB). Never logs
//! credentials, task titles, notes, or private payloads — only operation names,
//! counts, and millisecond durations.

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};
use std::time::Instant;

use chrono::Local;

const MAX_LOG_BYTES: u64 = 256 * 1024;

struct PerfSink {
    path: PathBuf,
    started_at: Instant,
    file_lock: Mutex<()>,
}

static SINK: OnceLock<PerfSink> = OnceLock::new();

/// Initialize file logging to `path` (called once during app startup).
pub fn init(path: PathBuf) {
    let _ = SINK.set(PerfSink {
        path,
        started_at: Instant::now(),
        file_lock: Mutex::new(()),
    });
    log("boot", "session started");
}

/// Milliseconds elapsed since [`init`] (or `0` in tests/CLI where `init` was not called).
#[must_use]
pub fn uptime_ms() -> u128 {
    SINK.get()
        .map_or(0, |sink| sink.started_at.elapsed().as_millis())
}

/// Record one timing line to stderr and `perf.log` (when initialized).
pub fn log(component: &str, message: &str) {
    let Some(sink) = SINK.get() else {
        return;
    };
    let stamp = Local::now().format("%H:%M:%S%.3f");
    let up = sink.started_at.elapsed().as_millis();
    let line = format!("[{stamp} +{up}ms] [{component}] {message}");
    eprintln!("{line}");

    let Ok(_guard) = sink.file_lock.lock() else {
        return;
    };
    if fs::metadata(&sink.path).is_ok_and(|meta| meta.len() > MAX_LOG_BYTES) {
        let _ = fs::write(&sink.path, b"");
    }
    if let Ok(mut file) = OpenOptions::new()
        .create(true)
        .append(true)
        .open(&sink.path)
    {
        let _ = writeln!(file, "{line}");
    }
}
