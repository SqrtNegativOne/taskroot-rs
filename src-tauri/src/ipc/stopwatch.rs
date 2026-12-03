//! Thin Tauri IPC adapters for the stopwatch feature.
//!
//! State transitions live in `features::stopwatch::state`, work-time crediting
//! and live task-title hydration live in `features::stopwatch::credits`, and
//! flowtime break-expiry scheduling lives in `features::stopwatch::tauri`.

use tauri_specta::Event;

use crate::error::AppError;
use crate::features::stopwatch::history::{StopwatchHistoryEntry, StopwatchHistoryKind};
use crate::features::stopwatch::{
    credits, reschedule_break_expiry, sync_break_expiry, with_manager, StopwatchLabelSource,
    StopwatchManager, StopwatchState, StopwatchTransition,
};
use crate::ipc::session::{client_for, settings_state, store_state};
use crate::ipc_events::{StopwatchUpdated, StoreUpdated};

// Keep `StopwatchHistoryKind` referenced so bindings keep exporting it via `ipc/mod.rs`.
const _: Option<StopwatchHistoryKind> = None;

fn emit(app: &tauri::AppHandle, state: StopwatchState) {
    let _ = StopwatchUpdated(state).emit(app);
}

async fn hydrate(app: &tauri::AppHandle, state: StopwatchState) -> StopwatchState {
    let store = store_state(app).ok();
    credits::hydrate_task_title(store.as_deref(), state).await
}

pub(crate) async fn credit_time_spent(
    app: &tauri::AppHandle,
    entries: &[StopwatchHistoryEntry],
) {
    if entries.is_empty() {
        return;
    }
    let state = match store_state(app) {
        Ok(state) => state,
        Err(error) => {
            eprintln!("Cannot credit stopwatch time: {error}");
            return;
        }
    };
    let client = match client_for(app).await {
        Ok(client) => client,
        Err(error) => {
            eprintln!("Cannot credit stopwatch time: {error}");
            return;
        }
    };
    if credits::credit_entries(&state, &client, entries).await {
        let _ = StoreUpdated.emit(app);
    }
}

async fn finish_transition(
    app: &tauri::AppHandle,
    transition: StopwatchTransition,
) -> StopwatchState {
    let hydrated = hydrate(app, transition.state).await;
    if let Ok(settings) = settings_state(app) {
        let clock_style = settings.settings().await.clock_style;
        sync_break_expiry(app, &hydrated, clock_style);
    }
    emit(app, hydrated.clone());
    credit_time_spent(app, &transition.entries).await;
    hydrated
}

pub(crate) async fn flush_and_credit_on_exit(app: &tauri::AppHandle) {
    let Ok(manager) = with_manager(app, |manager| Ok(manager.flush_for_exit())) else {
        return;
    };
    let Ok(transition) = manager else {
        return;
    };
    let hydrated = hydrate(app, transition.state).await;
    reschedule_break_expiry(app).await;
    emit(app, hydrated);
    if !transition.entries.is_empty() {
        let _ = tokio::time::timeout(
            std::time::Duration::from_secs(3),
            credit_time_spent(app, &transition.entries),
        )
        .await;
    }
}

/// Flush and clear the outgoing account's stopwatch focus, crediting any
/// accumulated work onto the outgoing account BEFORE it is swapped or cleared.
pub(crate) async fn clear_account_focus(app: &tauri::AppHandle) {
    let Ok(snapshot) = with_manager(app, StopwatchManager::snapshot) else {
        return;
    };
    let Some(task_id) = snapshot.task_id else {
        return;
    };
    let result = with_manager(app, |manager| manager.clear_task_if(&task_id));
    match result {
        Ok(Some(transition)) => {
            let hydrated = hydrate(app, transition.state).await;
            reschedule_break_expiry(app).await;
            emit(app, hydrated);
            credit_time_spent(app, &transition.entries).await;
        }
        Ok(None) => {}
        Err(error) => eprintln!("Could not clear the previous account's stopwatch focus: {error}"),
    }
}

/// Re-emit a freshly hydrated `StopwatchUpdated` when a task is edited so
/// windows immediately see renamed titles without running an extra task query.
pub(crate) async fn emit_if_focused_task(app: &tauri::AppHandle, task_id: &str) {
    let Ok(snapshot) = with_manager(app, StopwatchManager::snapshot) else {
        return;
    };
    if snapshot.task_id.as_deref() == Some(task_id) {
        let hydrated = hydrate(app, snapshot).await;
        emit(app, hydrated);
    }
}

/// Re-emit a hydrated snapshot if a task is currently focused (e.g. after
/// startup load or Refresh populates the store).
pub(crate) async fn emit_hydrated_snapshot(app: &tauri::AppHandle) {
    let Ok(snapshot) = with_manager(app, StopwatchManager::snapshot) else {
        return;
    };
    if snapshot.task_id.is_some() {
        let hydrated = hydrate(app, snapshot).await;
        emit(app, hydrated);
    }
}

/// # Errors
///
/// Returns [`AppError::Internal`] when the stopwatch state is not managed yet or
/// the system clock cannot be read.
#[tauri::command]
#[specta::specta]
pub async fn get_stopwatch_state(app: tauri::AppHandle) -> Result<StopwatchState, AppError> {
    let snapshot = with_manager(&app, StopwatchManager::snapshot)?;
    Ok(hydrate(&app, snapshot).await)
}

/// Return all persisted stopwatch work and break history entries.
///
/// # Errors
///
/// Returns [`AppError::Internal`] when the stopwatch state is not managed yet or
/// [`AppError::Store`] when history cannot be read.
#[tauri::command]
#[specta::specta]
pub fn get_stopwatch_history(app: tauri::AppHandle) -> Result<Vec<StopwatchHistoryEntry>, AppError> {
    with_manager(&app, StopwatchManager::history)
}

/// Start, pause or resume work.
///
/// # Errors
///
/// Returns [`AppError::InvalidInput`] while a break is active.
#[tauri::command]
#[specta::specta]
pub async fn toggle_stopwatch(app: tauri::AppHandle) -> Result<StopwatchState, AppError> {
    let transition = with_manager(&app, StopwatchManager::toggle_work)?;
    Ok(finish_transition(&app, transition).await)
}

/// Start a break from the work done so far (using `flowtime_break_divisor`
/// from `SettingsState`), or cancel an active break.
///
/// # Errors
///
/// Returns [`AppError::InvalidInput`] when the session is too short or its break
/// already finished.
#[tauri::command]
#[specta::specta]
pub async fn toggle_break(app: tauri::AppHandle) -> Result<StopwatchState, AppError> {
    let divisor = u32::try_from(settings_state(&app)?.settings().await.flowtime_break_divisor)
        .unwrap_or(5)
        .max(1);
    let transition = with_manager(&app, |manager| manager.toggle_break(divisor))?;
    Ok(finish_transition(&app, transition).await)
}

/// Toggle a timed pause using `pause_minutes` from `SettingsState`.
///
/// # Errors
///
/// Returns [`AppError::Internal`] when the stopwatch state is unavailable.
#[tauri::command]
#[specta::specta]
pub async fn toggle_pause(app: tauri::AppHandle) -> Result<StopwatchState, AppError> {
    let minutes = u64::try_from(settings_state(&app)?.settings().await.pause_minutes)
        .unwrap_or(10)
        .max(1);
    let transition = with_manager(&app, |manager| manager.toggle_pause(minutes))?;
    Ok(finish_transition(&app, transition).await)
}

/// Extend (`delta_minutes > 0`) or shrink an active timed pause by whole minutes. A
/// pause reduced to zero or below unpauses.
///
/// # Errors
///
/// Returns [`AppError::Internal`] when the stopwatch state is unavailable.
#[tauri::command]
#[specta::specta]
pub async fn adjust_pause(
    app: tauri::AppHandle,
    delta_minutes: i64,
) -> Result<StopwatchState, AppError> {
    let updated = with_manager(&app, |manager| manager.adjust_pause(delta_minutes))?;
    let hydrated = hydrate(&app, updated).await;
    emit(&app, hydrated.clone());
    Ok(hydrated)
}

/// Set or clear the mini tracker label recorded with work and break history.
/// Setting a label clears the local focus task.
///
/// # Errors
///
/// Returns [`AppError::Internal`] when the stopwatch state is unavailable.
#[tauri::command]
#[specta::specta]
pub async fn set_stopwatch_label(
    app: tauri::AppHandle,
    label: Option<String>,
    source: StopwatchLabelSource,
) -> Result<StopwatchState, AppError> {
    let transition = with_manager(&app, |manager| manager.set_label(label, source))?;
    Ok(finish_transition(&app, transition).await)
}

/// Point the stopwatch at a task, or clear the local focus pointer. This never
/// writes the task's `CalDAV` status.
///
/// # Errors
///
/// Returns [`AppError::Internal`] when the stopwatch state is unavailable.
#[tauri::command]
#[specta::specta]
pub async fn set_stopwatch_task(
    app: tauri::AppHandle,
    task_id: Option<String>,
    label: Option<String>,
) -> Result<StopwatchState, AppError> {
    let transition = with_manager(&app, |manager| manager.set_task(task_id, label))?;
    Ok(finish_transition(&app, transition).await)
}

/// Atomically focus `task_id` and start work if paused or stopped.
///
/// # Errors
///
/// Returns [`AppError::Internal`] when the stopwatch state is unavailable.
#[tauri::command]
#[specta::specta]
pub async fn start_focus_task(
    app: tauri::AppHandle,
    task_id: String,
) -> Result<StopwatchState, AppError> {
    let label = match store_state(&app) {
        Ok(store) => {
            store
                .read(|s| s.task(&task_id).map(|task| task.title.clone()))
                .await
        }
        Err(_) => None,
    };
    let transition = with_manager(&app, |manager| manager.start_focus_task(task_id, label))?;
    Ok(finish_transition(&app, transition).await)
}

/// Atomically pause any running work (clearing timed pauses) and clear focus.
///
/// # Errors
///
/// Returns [`AppError::Internal`] when the stopwatch state is unavailable.
#[tauri::command]
#[specta::specta]
pub async fn stop_focus(app: tauri::AppHandle) -> Result<StopwatchState, AppError> {
    let transition = with_manager(&app, StopwatchManager::stop_focus)?;
    Ok(finish_transition(&app, transition).await)
}

/// # Errors
///
/// Returns [`AppError::Internal`] when the stopwatch state is unavailable.
#[tauri::command]
#[specta::specta]
pub async fn reset_stopwatch(app: tauri::AppHandle) -> Result<StopwatchState, AppError> {
    let transition = with_manager(&app, StopwatchManager::reset)?;
    Ok(finish_transition(&app, transition).await)
}
