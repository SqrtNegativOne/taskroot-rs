//! App settings and per-component UI state storage.
//!
//! Both live in JSON files in the app data directory:
//! - `settings.json` holds one [`AppSettings`] object, read/written by
//!   `get_settings` / `update_setting`.
//! - `ui-state.json` is a flat `{ key: value }` map for arbitrary per-component
//!   UI state (filters, sorts, view modes, pane sizes) via `get_ui_state` /
//!   `set_ui_state`.
//!
//! The rule: if it is a typed app setting, it belongs in `AppSettings`; anything
//! else the frontend wants to remember goes to `ui-state.json`. Never smuggle UI
//! state into `settings.json` as ad-hoc `ui.*` keys.

mod clock_style;
mod colour_scheme;
pub mod metadata;
pub mod persist;
pub mod storage;

#[cfg(test)]
mod tests;

use serde::{Deserialize, Serialize};
use specta::Type;

use crate::error::AppError;

pub use clock_style::ClockStyle;
pub use colour_scheme::ColourScheme;
pub use metadata::{
    SettingKind, SettingMeta, SettingOption, SettingSection, SettingTab, SettingsSchema,
};
pub use storage::SettingsState;

pub const MAX_WAKE_UP_MINUTES: u16 = 23 * 60 + 59;
pub const VALID_TASK_DURATIONS: &[u32] = &[0, 15, 30, 45];
pub const MIN_BREAK_DIVISOR: u32 = 1;
pub const MIN_PAUSE_MINUTES: u32 = 1;
pub const MAX_TRACKER_OPACITY: u8 = 100;
pub const MIN_FOCUS_FEED_PORT: u16 = 1024;
pub const MAX_FOCUS_FEED_PORT: u16 = u16::MAX;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(default)]
pub struct AppSettings {
    pub colour_scheme: ColourScheme,
    pub default_task_list: String,
    pub default_event_list: String,
    pub earliest_wake_up_time: u16,
    pub default_task_duration: u32,
    pub clock_style: ClockStyle,
    pub flowtime_break_divisor: u32,
    pub pause_minutes: u32,
    pub mini_tracker_enabled: bool,
    pub tracker_opacity: u8,
    pub focus_feed_enabled: bool,
    pub focus_feed_port: u16,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            colour_scheme: ColourScheme::default(),
            default_task_list: String::new(),
            default_event_list: String::new(),
            earliest_wake_up_time: 0,
            default_task_duration: 0,
            clock_style: ClockStyle::default(),
            flowtime_break_divisor: 5,
            pause_minutes: 10,
            mini_tracker_enabled: false,
            tracker_opacity: 85,
            focus_feed_enabled: false,
            focus_feed_port: 8765,
        }
    }
}

/// Typed, tagged patch for updating a single field of [`AppSettings`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(tag = "key", content = "value", rename_all = "snake_case")]
pub enum SettingPatch {
    ColourScheme(ColourScheme),
    DefaultTaskList(String),
    DefaultEventList(String),
    EarliestWakeUpTime(u16),
    DefaultTaskDuration(u32),
    ClockStyle(ClockStyle),
    FlowtimeBreakDivisor(u32),
    PauseMinutes(u32),
    MiniTrackerEnabled(bool),
    TrackerOpacity(u8),
    FocusFeedEnabled(bool),
    FocusFeedPort(u16),
}

impl AppSettings {
    /// Presentation metadata for every persisted setting, in display order.
    #[must_use]
    pub fn setting_metadata() -> Vec<SettingMeta> {
        metadata::setting_metadata()
    }

    /// Validate and apply `patch` onto `self`.
    ///
    /// Returns `Ok(true)` if the value changed, `Ok(false)` if unchanged.
    ///
    /// # Errors
    ///
    /// Returns [`AppError::InvalidInput`] when a numeric or time value violates
    /// its allowed bounds or choices.
    pub fn apply_patch(&mut self, patch: SettingPatch) -> Result<bool, AppError> {
        let changed = match patch {
            SettingPatch::ColourScheme(v) => replace(&mut self.colour_scheme, v),
            SettingPatch::DefaultTaskList(v) => replace(&mut self.default_task_list, v),
            SettingPatch::DefaultEventList(v) => replace(&mut self.default_event_list, v),
            SettingPatch::EarliestWakeUpTime(v) => {
                if v > MAX_WAKE_UP_MINUTES {
                    return Err(AppError::InvalidInput(format!(
                        "earliest_wake_up_time must be between 0 and {MAX_WAKE_UP_MINUTES}"
                    )));
                }
                replace(&mut self.earliest_wake_up_time, v)
            }
            SettingPatch::DefaultTaskDuration(v) => {
                if !VALID_TASK_DURATIONS.contains(&v) {
                    return Err(AppError::InvalidInput(format!(
                        "default_task_duration must be one of {VALID_TASK_DURATIONS:?}"
                    )));
                }
                replace(&mut self.default_task_duration, v)
            }
            SettingPatch::ClockStyle(v) => replace(&mut self.clock_style, v),
            SettingPatch::FlowtimeBreakDivisor(v) => {
                if v < MIN_BREAK_DIVISOR {
                    return Err(AppError::InvalidInput(format!(
                        "flowtime_break_divisor must be at least {MIN_BREAK_DIVISOR}"
                    )));
                }
                replace(&mut self.flowtime_break_divisor, v)
            }
            SettingPatch::PauseMinutes(v) => {
                if v < MIN_PAUSE_MINUTES {
                    return Err(AppError::InvalidInput(format!(
                        "pause_minutes must be at least {MIN_PAUSE_MINUTES}"
                    )));
                }
                replace(&mut self.pause_minutes, v)
            }
            SettingPatch::MiniTrackerEnabled(v) => replace(&mut self.mini_tracker_enabled, v),
            SettingPatch::TrackerOpacity(v) => {
                if v > MAX_TRACKER_OPACITY {
                    return Err(AppError::InvalidInput(format!(
                        "tracker_opacity must be between 0 and {MAX_TRACKER_OPACITY}"
                    )));
                }
                replace(&mut self.tracker_opacity, v)
            }
            SettingPatch::FocusFeedEnabled(v) => replace(&mut self.focus_feed_enabled, v),
            SettingPatch::FocusFeedPort(v) => {
                if v < MIN_FOCUS_FEED_PORT {
                    return Err(AppError::InvalidInput(format!(
                        "focus_feed_port must be between {MIN_FOCUS_FEED_PORT} and {MAX_FOCUS_FEED_PORT}"
                    )));
                }
                replace(&mut self.focus_feed_port, v)
            }
        };
        Ok(changed)
    }
}

fn replace<T: PartialEq>(slot: &mut T, next: T) -> bool {
    if *slot == next {
        return false;
    }
    *slot = next;
    true
}
