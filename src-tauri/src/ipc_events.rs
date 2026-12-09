//! Typed Tauri events shared between Rust and the webview via `tauri-specta`.

use serde::{Deserialize, Serialize};
use specta::Type;
use tauri_specta::Event;

use crate::features::calendar::{StoreLoadStatus, UndoState};
use crate::features::stopwatch::StopwatchState;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct StoreChangeScope {
    pub tasks: bool,
    pub events: bool,
    pub calendars: bool,
}

impl StoreChangeScope {
    #[must_use]
    pub const fn all() -> Self {
        Self {
            tasks: true,
            events: true,
            calendars: true,
        }
    }

    #[must_use]
    pub const fn tasks() -> Self {
        Self {
            tasks: true,
            events: false,
            calendars: false,
        }
    }

    #[must_use]
    pub const fn events() -> Self {
        Self {
            tasks: false,
            events: true,
            calendars: false,
        }
    }

    #[must_use]
    pub const fn calendars() -> Self {
        Self {
            tasks: false,
            events: false,
            calendars: true,
        }
    }

    #[must_use]
    pub const fn tasks_and_events() -> Self {
        Self {
            tasks: true,
            events: true,
            calendars: false,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Type, Event)]
pub struct StopwatchUpdated(pub StopwatchState);

#[derive(Debug, Clone, Copy, Serialize, Deserialize, Type, Event)]
pub struct AccountChanged;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type, Event)]
pub struct StoreUpdated(pub StoreChangeScope);

#[derive(Debug, Clone, Copy, Serialize, Deserialize, Type, Event)]
pub struct SettingsUpdated;

#[derive(Debug, Clone, Copy, Serialize, Deserialize, Type, Event)]
pub struct ScreenEffect;

#[derive(Debug, Clone, Serialize, Deserialize, Type, Event)]
pub struct LauncherNavigate(pub String);

#[derive(Debug, Clone, Serialize, Deserialize, Type, Event)]
pub struct StoreStatusChanged(pub StoreLoadStatus);

#[derive(Debug, Clone, Serialize, Deserialize, Type, Event)]
pub struct UndoStateChanged(pub UndoState);
