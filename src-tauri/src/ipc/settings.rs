//! IPC commands for `settings.json` and `ui-state.json`.
//!
//! Persistence and validation live in `settings`; this adapter also triggers
//! live runtime side effects (mini tracker window visibility, focus feed
//! reconfiguration, flowtime break-expiry rescheduling) when relevant settings
//! change.

use serde_json::Value;
use tauri::Manager;
use tauri_specta::Event;

use crate::error::AppError;
use crate::features::stopwatch;
use crate::ipc::session::settings_state;
use crate::ipc_events::SettingsUpdated;
use crate::platform;
use crate::settings::{metadata, storage, AppSettings, SettingPatch, SettingsSchema};

/// The settings screen's tab/section/setting metadata.
#[tauri::command]
#[specta::specta]
#[must_use]
pub fn get_settings_schema() -> SettingsSchema {
    metadata::settings_schema()
}

/// # Errors
///
/// Returns an error when the settings state is not initialized.
#[tauri::command]
#[specta::specta]
pub async fn get_settings(app: tauri::AppHandle) -> Result<AppSettings, AppError> {
    let state = settings_state(&app)?;
    storage::read_settings(&state).await
}

/// Validate, persist, and apply live side effects for one setting update.
///
/// # Errors
///
/// Returns [`AppError::InvalidInput`] when the value violates bounds/options,
/// [`AppError::Store`] when `settings.json` cannot be written, or
/// [`AppError::Internal`] when a live runtime hook (window/focus-feed) fails.
#[tauri::command]
#[specta::specta]
pub async fn update_setting(app: tauri::AppHandle, patch: SettingPatch) -> Result<(), AppError> {
    let state = settings_state(&app)?;
    storage::write_setting(&state, patch.clone()).await?;
    let _ = SettingsUpdated.emit(&app);

    match patch {
        SettingPatch::MiniTrackerEnabled(visible) => {
            platform::set_minitracker_visible(&app, visible)
                .await
                .map_err(|e| AppError::Internal(format!("Failed to update mini tracker window: {e}")))?;
        }
        SettingPatch::FocusFeedEnabled(_) | SettingPatch::FocusFeedPort(_) => {
            if let Some(feed) = app.try_state::<stopwatch::FocusFeedController>() {
                let current = state.settings().await;
                feed.reconfigure(current.focus_feed_enabled, current.focus_feed_port)
                    .await
                    .map_err(|e| {
                        AppError::Internal(format!("Failed to reconfigure focus feed: {e}"))
                    })?;
            }
        }
        SettingPatch::ClockStyle(_) => {
            stopwatch::reschedule_break_expiry(&app).await;
        }
        _ => {}
    }

    Ok(())
}

/// Read per-component UI state (filters, sorts, view modes, pane sizes).
/// Returns `null` for an unknown key.
///
/// # Errors
///
/// Returns an error when the settings state is not initialized.
#[tauri::command]
#[specta::specta]
pub async fn get_ui_state(app: tauri::AppHandle, key: String) -> Result<Value, AppError> {
    let state = settings_state(&app)?;
    storage::read_ui_state(&state, &key).await
}

/// Persist per-component UI state. See [`get_ui_state`].
///
/// # Errors
///
/// Returns an error when the settings state is not initialized or `ui-state.json`
/// cannot be written.
#[tauri::command]
#[specta::specta]
pub async fn set_ui_state(
    app: tauri::AppHandle,
    key: String,
    value: Value,
) -> Result<(), AppError> {
    let state = settings_state(&app)?;
    storage::write_ui_state(&state, &key, &value).await
}
