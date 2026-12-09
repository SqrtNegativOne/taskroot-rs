//! Thin Tauri commands for session undo/redo and store load status.

use tauri::AppHandle;

use crate::error::AppError;
use crate::features::calendar::{redo as calendar_redo, undo as calendar_undo};
use crate::features::calendar::{StoreLoadStatus, UndoOutcome, UndoState, UndoTarget};
use crate::ipc::session::{emit_store_updated, store_state};
use crate::ipc_events::StoreChangeScope;

/// Return the current lifecycle phase of the `CalDAV` load (`idle`, `loading`,
/// `ready`, or `error`).
///
/// # Errors
/// Returns [`AppError::NotReady`] if the store is not initialized.
#[tauri::command]
#[specta::specta]
pub async fn get_store_status(app: AppHandle) -> Result<StoreLoadStatus, AppError> {
    Ok(store_state(&app)?.load_status())
}

/// Return current undo/redo stack availability and labels.
///
/// # Errors
/// Returns [`AppError::NotReady`] if the store is not initialized.
#[tauri::command]
#[specta::specta]
pub async fn get_undo_state(app: AppHandle) -> Result<UndoState, AppError> {
    Ok(store_state(&app)?.undo_state())
}

/// Undo the most recent calendar/task mutation.
///
/// # Errors
/// Returns [`AppError::Conflict`] if an affected item changed externally, or
/// propagates transport/account errors.
#[tauri::command]
#[specta::specta]
pub async fn undo(app: AppHandle) -> Result<Option<UndoOutcome>, AppError> {
    let state = store_state(&app)?;
    let accounts = super::accounts::service(&app)?;
    let outcome = calendar_undo(&state, UndoTarget::Account(&accounts)).await?;
    if let Some(ref outcome) = outcome {
        emit_store_updated(
            &app,
            StoreChangeScope {
                tasks: outcome.tasks,
                events: outcome.events,
                calendars: outcome.calendars,
            },
        );
    }
    Ok(outcome)
}

/// Redo the most recently undone calendar/task mutation.
///
/// # Errors
/// Returns [`AppError::Conflict`] if an affected item changed externally, or
/// propagates transport/account errors.
#[tauri::command]
#[specta::specta]
pub async fn redo(app: AppHandle) -> Result<Option<UndoOutcome>, AppError> {
    let state = store_state(&app)?;
    let accounts = super::accounts::service(&app)?;
    let outcome = calendar_redo(&state, UndoTarget::Account(&accounts)).await?;
    if let Some(ref outcome) = outcome {
        emit_store_updated(
            &app,
            StoreChangeScope {
                tasks: outcome.tasks,
                events: outcome.events,
                calendars: outcome.calendars,
            },
        );
    }
    Ok(outcome)
}
