use tauri_specta::Event;

use crate::error::AppError;
use crate::features::calendar as domain;
use crate::features::calendar::ops;
use crate::features::stopwatch::notify_focus_feed;
use crate::ipc::session::{client_for, settings_state, store_state};
use crate::ipc_events::StoreUpdated;

async fn clear_focus(app: &tauri::AppHandle, task_id: &str) {
    let Ok(Some(transition)) =
        crate::features::stopwatch::with_manager(app, |manager| manager.clear_task_if(task_id))
    else {
        return;
    };
    crate::features::stopwatch::reschedule_break_expiry(app).await;
    super::stopwatch::emit(app, transition.state);
    super::stopwatch::credit_time_spent(app, &transition.entries).await;
}

/// # Errors
///
/// Returns an error when the account/store is unavailable or the `CalDAV` write
/// fails. The row is never kept locally on failure.
#[tauri::command]
#[specta::specta]
pub async fn create_task(app: tauri::AppHandle, task: domain::AppTask) -> Result<(), AppError> {
    let client = client_for(&app).await?;
    let state = store_state(&app)?;
    let default_list = settings_state(&app)?.default_task_list().await;
    ops::create_task(&state, &client, task, default_list.as_deref()).await?;
    let _ = StoreUpdated.emit(&app);
    notify_focus_feed(&app);
    Ok(())
}

/// # Errors
///
/// Returns an error when the task is missing or the `CalDAV` write fails.
#[tauri::command]
#[specta::specta]
pub async fn update_task(
    app: tauri::AppHandle,
    id: String,
    patches: Vec<domain::TaskPatch>,
) -> Result<(), AppError> {
    let completed = domain::patches_mark_task_done(&patches);
    let client = client_for(&app).await?;
    let state = store_state(&app)?;
    let default_list = settings_state(&app)?.default_task_list().await;
    ops::update_task(&state, &client, &id, &patches, default_list.as_deref()).await?;
    if completed {
        clear_focus(&app, &id).await;
    } else {
        super::stopwatch::emit_if_focused_task(&app, &id).await;
    }
    let _ = StoreUpdated.emit(&app);
    notify_focus_feed(&app);
    Ok(())
}

/// # Errors
///
/// Returns an error when the `CalDAV` delete fails.
#[tauri::command]
#[specta::specta]
pub async fn delete_task(app: tauri::AppHandle, id: String) -> Result<(), AppError> {
    let client = client_for(&app).await?;
    let state = store_state(&app)?;
    ops::delete_task(&state, &client, &id).await?;
    clear_focus(&app, &id).await;
    let _ = StoreUpdated.emit(&app);
    notify_focus_feed(&app);
    Ok(())
}

/// # Errors
///
/// Returns an error if the store is not initialized.
#[tauri::command]
#[specta::specta]
pub async fn get_past_due_task_ids(app: tauri::AppHandle) -> Result<Vec<String>, AppError> {
    let state = store_state(&app)?;
    Ok(state.read(ops::past_due_task_ids).await)
}
