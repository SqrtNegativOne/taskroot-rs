//! Managed settings and per-component UI-state storage, decoupled from the
//! calendar store.

use std::path::PathBuf;

use serde_json::{Map, Value};
use tokio::sync::RwLock;

use crate::error::AppError;
use crate::settings::{persist, AppSettings};

struct SettingsStore {
    data_dir: PathBuf,
    settings: AppSettings,
    ui_state: Map<String, Value>,
}

/// Managed global settings and per-component UI state backed by `settings.json`
/// and `ui-state.json`.
///
/// Uses a read-write lock so concurrent reads (`get_settings`, `get_ui_state`,
/// default-calendar resolution) do not block each other or the `CalDAV` store.
pub struct SettingsState(RwLock<SettingsStore>);

impl SettingsState {
    /// Load `settings.json` and `ui-state.json` from `data_dir`.
    #[must_use]
    pub fn load(data_dir: PathBuf) -> Self {
        let settings = persist::read_settings(&data_dir);
        let ui_state = persist::read_ui_state(&data_dir);
        Self(RwLock::new(SettingsStore {
            data_dir,
            settings,
            ui_state,
        }))
    }

    /// Borrow the loaded settings before transferring ownership into managed state.
    #[must_use]
    pub fn current_settings(&mut self) -> &AppSettings {
        &self.0.get_mut().settings
    }

    #[must_use]
    pub async fn settings(&self) -> AppSettings {
        self.0.read().await.settings.clone()
    }

    #[must_use]
    pub async fn default_task_list(&self) -> Option<String> {
        let href = self.0.read().await.settings.default_task_list.clone();
        (!href.is_empty()).then_some(href)
    }

    #[must_use]
    pub async fn default_event_list(&self) -> Option<String> {
        let href = self.0.read().await.settings.default_event_list.clone();
        (!href.is_empty()).then_some(href)
    }
}

/// # Errors
///
/// This read cannot fail; the signature mirrors the command boundary.
pub async fn read_settings(state: &SettingsState) -> Result<AppSettings, AppError> {
    Ok(state.settings().await)
}

/// # Errors
///
/// Returns [`AppError::InvalidInput`] for a known key with a wrongly-typed
/// value, or [`AppError::Store`] when the JSON file cannot be written.
pub async fn write_setting(
    state: &SettingsState,
    key: &str,
    value: &Value,
) -> Result<(), AppError> {
    let mut guard = state.0.write().await;
    let mut next = guard.settings.clone();
    if !persist::apply_setting(&mut next, key, value)? {
        return Ok(());
    }
    persist::write_settings(&guard.data_dir, &next)?;
    guard.settings = next;
    drop(guard);
    Ok(())
}

/// # Errors
///
/// This read cannot fail; the signature mirrors the command boundary.
pub async fn read_ui_state(state: &SettingsState, key: &str) -> Result<Value, AppError> {
    let guard = state.0.read().await;
    Ok(guard.ui_state.get(key).cloned().unwrap_or(Value::Null))
}

/// # Errors
///
/// Returns [`AppError::Store`] when the UI-state file cannot be written.
pub async fn write_ui_state(
    state: &SettingsState,
    key: &str,
    value: &Value,
) -> Result<(), AppError> {
    let mut guard = state.0.write().await;
    let mut next = guard.ui_state.clone();
    next.insert(key.to_string(), value.clone());
    persist::write_ui_state(&guard.data_dir, &next)?;
    guard.ui_state = next;
    drop(guard);
    Ok(())
}

/// The whole UI-state map, used by tests.
#[cfg(test)]
#[must_use]
pub async fn all_ui_state(state: &SettingsState) -> Map<String, Value> {
    state.0.read().await.ui_state.clone()
}
