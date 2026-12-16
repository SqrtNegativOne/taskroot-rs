//! Shared Tauri plumbing for commands that touch the `CalDAV` account or store.

use std::time::Duration;

use tauri::{AppHandle, Manager, State};
use tauri_specta::Event;

use crate::error::AppError;
use crate::features::calendar::{
    account::{ClientLease, RefreshProgress},
    CalendarComponent, StoreLoadStatus, StoreState,
};
use crate::ipc_events::{StoreChangeScope, StoreStatusChanged, StoreUpdated, UndoStateChanged};
use crate::settings::SettingsState;

pub(crate) use crate::features::calendar::app_calendar;

/// Emit a scoped [`StoreUpdated`] event, sync undo availability, and wake the
/// localhost focus feed when tasks or calendars changed.
pub(crate) fn emit_store_updated(app: &AppHandle, scope: StoreChangeScope) {
    let _ = StoreUpdated(scope).emit(app);
    emit_undo_state(app);
    if scope.tasks || scope.calendars {
        crate::features::stopwatch::notify_focus_feed(app);
    }
}

pub(crate) fn emit_undo_state(app: &AppHandle) {
    if let Ok(state) = store_state(app) {
        let _ = UndoStateChanged(state.undo_state()).emit(app);
    }
}

pub(crate) fn set_load_status(app: &AppHandle, status: StoreLoadStatus) {
    if let Ok(state) = store_state(app) {
        state.set_load_status(status.clone());
    }
    let _ = StoreStatusChanged(status).emit(app);
}

/// How many times the startup load retries a transient transport failure.
///
/// The app is often launched by the desktop session before the local Radicale
/// process has started listening. Backoff starts fast (`200 ms`) and caps at
/// `2 s` so a quick local server populates immediately without waiting 2 s per
/// hiccup.
const STARTUP_LOAD_ATTEMPTS: u32 = 20;
const STARTUP_RETRY_BACKOFF_MS: [u64; 5] = [200, 400, 800, 1500, 2000];

fn retry_delay(attempt: u32) -> Duration {
    let idx = usize::try_from(attempt.saturating_sub(1))
        .unwrap_or(STARTUP_RETRY_BACKOFF_MS.len().saturating_sub(1))
        .min(STARTUP_RETRY_BACKOFF_MS.len().saturating_sub(1));
    Duration::from_millis(
        STARTUP_RETRY_BACKOFF_MS
            .get(idx)
            .copied()
            .unwrap_or(2000),
    )
}

/// The process-wide HTTP client plus the stored account credentials.
///
/// # Errors
///
/// Returns [`AppError::Auth`] when no account/password is available and
/// [`AppError::Internal`] when the HTTP client was never initialized.
pub(crate) async fn client_for(app: &AppHandle) -> Result<ClientLease, AppError> {
    super::accounts::service(app)?.client().await
}

/// # Errors
///
/// Returns [`AppError::NotReady`] when the store was never initialized.
pub(crate) fn store_state(app: &AppHandle) -> Result<State<'_, StoreState>, AppError> {
    app.try_state::<StoreState>()
        .ok_or_else(|| AppError::NotReady("The store is not initialized".to_string()))
}

/// # Errors
///
/// Returns [`AppError::NotReady`] when the settings state was never initialized.
pub(crate) fn settings_state(app: &AppHandle) -> Result<State<'_, SettingsState>, AppError> {
    app.try_state::<SettingsState>()
        .ok_or_else(|| AppError::NotReady("Settings state is not initialized".to_string()))
}

/// Reload every collection, emitting progressive updates on a cold start and
/// an atomic refresh once data is loaded.
///
/// # Errors
///
/// Returns the account/transport/parse failure from the load.
pub(crate) async fn load_all(app: &AppHandle) -> Result<(), AppError> {
    load_all_inner(app, true).await
}

async fn load_all_inner(app: &AppHandle, report_error_status: bool) -> Result<(), AppError> {
    set_load_status(app, StoreLoadStatus::Loading);
    let state = store_state(app)?;
    let progress_handle = app.clone();
    let result = super::accounts::service(app)?
        .refresh_with_progress(&state, move |progress| {
            let scope = match progress {
                RefreshProgress::Calendars => StoreChangeScope::calendars(),
                RefreshProgress::Collection(CalendarComponent::VTodo) => StoreChangeScope::tasks(),
                RefreshProgress::Collection(CalendarComponent::VEvent) => {
                    StoreChangeScope::events()
                }
            };
            emit_store_updated(&progress_handle, scope);
        })
        .await;

    match result {
        Ok(()) => {
            set_load_status(app, StoreLoadStatus::Ready);
            super::stopwatch::emit_hydrated_snapshot(app).await;
            emit_store_updated(app, StoreChangeScope::all());
            Ok(())
        }
        Err(error) => {
            if report_error_status {
                set_load_status(
                    app,
                    StoreLoadStatus::Error {
                        message: error.to_string(),
                    },
                );
            }
            Err(error)
        }
    }
}

/// Start the one-shot startup load, retrying while the server is still starting.
pub(crate) fn start_load(app: AppHandle) {
    tauri::async_runtime::spawn(async move {
        for attempt in 1..=STARTUP_LOAD_ATTEMPTS {
            crate::perf::log("startup", &format!("load attempt {attempt} start"));
            let is_last = attempt == STARTUP_LOAD_ATTEMPTS;
            match load_all_inner(&app, is_last).await {
                Ok(()) => {
                    crate::perf::log("startup", &format!("load attempt {attempt} ready"));
                    return;
                }
                Err(error) => {
                    let retry = matches!(&error, AppError::Remote(_)) && !is_last;
                    if !retry {
                        if matches!(&error, AppError::Auth(_)) {
                            set_load_status(&app, StoreLoadStatus::Ready);
                        } else {
                            set_load_status(
                                &app,
                                StoreLoadStatus::Error {
                                    message: error.to_string(),
                                },
                            );
                        }
                        crate::perf::log("startup", &format!("load failed: {error}"));
                        return;
                    }
                    let delay = retry_delay(attempt);
                    crate::perf::log(
                        "startup",
                        &format!(
                            "load attempt {attempt} failed ({error}); retrying in {}ms",
                            delay.as_millis()
                        ),
                    );
                    tokio::time::sleep(delay).await;
                }
            }
        }
    });
}
