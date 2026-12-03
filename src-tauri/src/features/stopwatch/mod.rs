//! Stopwatch feature.
//!
//! [`state`] is the pure clock/state machine (usable headlessly), [`history`]
//! persists completed work/break segments, [`credits`] coordinates task
//! `time_spent` crediting and title hydration, and [`tauri`] adapts managed
//! state and flowtime break-expiry scheduling to `AppHandle`.

pub mod credits;
#[allow(unreachable_pub)]
mod feed;
#[allow(unreachable_pub)]
mod focus;
#[allow(unreachable_pub)]
pub mod history;
#[allow(unreachable_pub)]
mod state;
#[allow(unreachable_pub)]
mod tauri;

pub use feed::FocusFeedController;
pub use state::{
    StopwatchLabelSource, StopwatchManager, StopwatchPhase, StopwatchState, StopwatchTransition,
    LONG_BREAK_THRESHOLD_MS, MIN_WORK_FOR_BREAK_MS,
};
pub use tauri::{notify_focus_feed, reschedule_break_expiry, sync_break_expiry, BreakExpiryTimer};
pub(crate) use tauri::with_manager;
