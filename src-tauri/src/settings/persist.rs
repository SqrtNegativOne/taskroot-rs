//! Settings and UI state JSON persistence backed by [`crate::storage`].

use std::path::{Path, PathBuf};

use serde_json::{Map, Value};

use crate::error::AppError;
use crate::settings::AppSettings;
use crate::storage;

#[must_use]
pub fn settings_path(dir: &Path) -> PathBuf {
    dir.join(storage::SETTINGS_FILE)
}

#[must_use]
pub fn ui_state_path(dir: &Path) -> PathBuf {
    dir.join(storage::UI_STATE_FILE)
}

/// Read `settings.json`. A malformed file is renamed `.bad` and defaults are
/// used; fields are never half-applied.
#[must_use]
pub fn read_settings(dir: &Path) -> AppSettings {
    let path = settings_path(dir);
    match storage::read_json_or_quarantine(&path) {
        Ok(Some(settings)) => settings,
        Ok(None) => AppSettings::default(),
        Err(error) => {
            eprintln!("{error}; starting from defaults");
            AppSettings::default()
        }
    }
}

#[must_use]
pub fn read_ui_state(dir: &Path) -> Map<String, Value> {
    let path = ui_state_path(dir);
    match storage::read_optional_json::<Map<String, Value>>(&path) {
        Ok(Some(map)) => map,
        Ok(None) => Map::new(),
        Err(error) => {
            eprintln!("{error}");
            Map::new()
        }
    }
}

/// # Errors
///
/// Returns an error if the settings cannot be written.
pub fn write_settings(dir: &Path, settings: &AppSettings) -> Result<(), AppError> {
    storage::write_json_atomic(&settings_path(dir), settings)
}

/// # Errors
///
/// Returns an error if the UI state cannot be written.
pub fn write_ui_state(dir: &Path, ui_state: &Map<String, Value>) -> Result<(), AppError> {
    storage::write_json_atomic(&ui_state_path(dir), ui_state)
}
