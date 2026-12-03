//! Tauri adapter: resolve managed stopwatch state and schedule event-driven
//! flowtime break expiry.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use tauri::async_runtime::JoinHandle;
use tauri::{AppHandle, Manager};
use tokio::time::Instant;

use crate::error::AppError;
use crate::features::calendar::StoreState;
use crate::settings::{ClockStyle, SettingsState};

use super::credits;
use super::feed::FocusFeedController;
use super::state::{current_epoch_millis, StopwatchManager, StopwatchPhase, StopwatchState};

/// Callback supplied by `bootstrap` to emit a typed `StopwatchUpdated` event
/// without `features/` importing `ipc` or `ipc_events`.
pub type EmitStopwatch = Arc<dyn Fn(&AppHandle, StopwatchState) + Send + Sync>;

#[derive(Default)]
struct TimerSlot(Mutex<Option<JoinHandle<()>>>);

impl TimerSlot {
    fn cancel(&self) {
        if let Ok(mut guard) = self.0.lock() {
            if let Some(handle) = guard.take() {
                handle.abort();
            }
        }
    }

    fn replace(&self, handle: JoinHandle<()>) {
        if let Ok(mut guard) = self.0.lock() {
            if let Some(prev) = guard.replace(handle) {
                prev.abort();
            }
        } else {
            handle.abort();
        }
    }
}

/// Manages a single cancellable `tokio::time::sleep_until` timer for flowtime
/// break expiry across the entire app (replacing multi-window frontend effects).
pub struct BreakExpiryTimer {
    slot: TimerSlot,
    emit: EmitStopwatch,
}

impl BreakExpiryTimer {
    #[must_use]
    pub fn new(emit: EmitStopwatch) -> Self {
        Self {
            slot: TimerSlot::default(),
            emit,
        }
    }

    pub fn cancel(&self) {
        self.slot.cancel();
    }

    /// Arm, reschedule, or cancel the break-expiry timer to match `state` and `clock_style`.
    pub fn sync(&self, app: &AppHandle, state: &StopwatchState, clock_style: ClockStyle) {
        let Ok(now) = current_epoch_millis() else {
            self.slot.cancel();
            return;
        };
        let Some(delay) = break_expiry_delay(state, clock_style, now) else {
            self.slot.cancel();
            return;
        };
        let app = app.clone();
        let emit = Arc::clone(&self.emit);
        let Some(deadline) = Instant::now().checked_add(delay) else {
            self.slot.cancel();
            return;
        };
        let handle = tauri::async_runtime::spawn(async move {
            tokio::time::sleep_until(deadline).await;
            complete_if_flowtime_break_due(&app, &emit).await;
        });
        self.slot.replace(handle);
    }
}

/// Decision when the break-expiry timer wakes and checks wall-clock time.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ExpiryCheck {
    Ignore,
    Rearm(Duration),
    Complete,
}

fn evaluate_break_expiry(
    state: &StopwatchState,
    clock_style: ClockStyle,
    now: u64,
) -> ExpiryCheck {
    if clock_style != ClockStyle::Flowtime || state.phase != StopwatchPhase::Breaking {
        return ExpiryCheck::Ignore;
    }
    match state.break_remaining_ms(now) {
        0 => ExpiryCheck::Complete,
        remaining => ExpiryCheck::Rearm(Duration::from_millis(remaining)),
    }
}

/// Compute how long until a flowtime break expires, or `None` when no timer
/// should be armed (counter mode or not currently breaking).
#[must_use]
fn break_expiry_delay(
    state: &StopwatchState,
    clock_style: ClockStyle,
    now: u64,
) -> Option<Duration> {
    match evaluate_break_expiry(state, clock_style, now) {
        ExpiryCheck::Ignore => None,
        ExpiryCheck::Complete => Some(Duration::ZERO),
        ExpiryCheck::Rearm(delay) => Some(delay),
    }
}

async fn complete_if_flowtime_break_due(app: &AppHandle, emit: &EmitStopwatch) {
    let Some(settings_state) = app.try_state::<SettingsState>() else {
        return;
    };
    let clock_style = settings_state.settings().await.clock_style;
    let Ok(now) = current_epoch_millis() else {
        return;
    };
    let Ok(current) = with_manager(app, StopwatchManager::snapshot) else {
        return;
    };
    match evaluate_break_expiry(&current, clock_style, now) {
        ExpiryCheck::Ignore => return,
        ExpiryCheck::Rearm(_) => {
            // Re-arm if monotonic Instant woke slightly ahead of SystemTime (jitter / NTP skew).
            sync_break_expiry(app, &current, clock_style);
            return;
        }
        ExpiryCheck::Complete => {}
    }
    let Ok(transition) = with_manager(app, StopwatchManager::complete_break) else {
        return;
    };
    let store = app.try_state::<StoreState>();
    let hydrated = credits::hydrate_task_title(store.as_deref(), transition.state).await;
    emit(app, hydrated);
    notify_focus_feed(app);
}

/// Wake the managed localhost focus feed (if running) so SSE clients receive
/// an immediate snapshot update.
pub fn notify_focus_feed(app: &AppHandle) {
    if let Some(feed) = app.try_state::<FocusFeedController>() {
        feed.notify_changed();
    }
}

pub fn with_manager<T>(
    app: &AppHandle,
    apply: impl FnOnce(&StopwatchManager) -> Result<T, AppError>,
) -> Result<T, AppError> {
    let manager = app
        .try_state::<StopwatchManager>()
        .ok_or_else(|| AppError::Internal("Stopwatch state not initialized yet".to_string()))?;
    apply(manager.inner())
}

/// Sync the managed break-expiry timer for an already-known `state` and `clock_style`.
pub fn sync_break_expiry(app: &AppHandle, state: &StopwatchState, clock_style: ClockStyle) {
    if let Some(timer) = app.try_state::<BreakExpiryTimer>() {
        timer.sync(app, state, clock_style);
    }
}

/// Re-read `ClockStyle` and the current stopwatch snapshot to arm or cancel
/// break expiry (used on transitions and when `clock_style` changes in settings).
pub async fn reschedule_break_expiry(app: &AppHandle) {
    let Some(timer) = app.try_state::<BreakExpiryTimer>() else {
        return;
    };
    let Some(settings_state) = app.try_state::<SettingsState>() else {
        timer.cancel();
        return;
    };
    let clock_style = settings_state.settings().await.clock_style;
    let Ok(snapshot) = with_manager(app, StopwatchManager::snapshot) else {
        timer.cancel();
        return;
    };
    timer.sync(app, &snapshot, clock_style);
}

#[cfg(test)]
mod tests {
    use std::future::Future;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use tokio::sync::oneshot;

    use super::*;

    fn schedule_in_slot<F, Fut>(slot: &TimerSlot, delay: Option<Duration>, on_fire: F)
    where
        F: FnOnce() -> Fut + Send + 'static,
        Fut: Future<Output = ()> + Send + 'static,
    {
        let Some(delay) = delay else {
            slot.cancel();
            return;
        };
        let Some(deadline) = Instant::now().checked_add(delay) else {
            slot.cancel();
            return;
        };
        slot.replace(tauri::async_runtime::spawn(async move {
            tokio::time::sleep_until(deadline).await;
            on_fire().await;
        }));
    }

    #[test]
    fn break_expiry_delay_only_arms_for_flowtime_breaks() {
        let breaking = StopwatchState {
            phase: StopwatchPhase::Breaking,
            break_duration: 60_000,
            break_started_at: Some(10_000),
            ..StopwatchState::default()
        };

        assert_eq!(
            evaluate_break_expiry(&breaking, ClockStyle::Flowtime, 25_000),
            ExpiryCheck::Rearm(Duration::from_secs(45))
        );
        assert_eq!(
            evaluate_break_expiry(&breaking, ClockStyle::Flowtime, 90_000),
            ExpiryCheck::Complete
        );
        assert_eq!(
            evaluate_break_expiry(&breaking, ClockStyle::Counter, 25_000),
            ExpiryCheck::Ignore
        );
        assert_eq!(
            break_expiry_delay(&breaking, ClockStyle::Flowtime, 25_000),
            Some(Duration::from_secs(45))
        );
        assert_eq!(
            break_expiry_delay(&breaking, ClockStyle::Flowtime, 90_000),
            Some(Duration::ZERO)
        );
        assert_eq!(
            break_expiry_delay(&breaking, ClockStyle::Counter, 25_000),
            None
        );

        let running = StopwatchState {
            phase: StopwatchPhase::Running,
            ..StopwatchState::default()
        };
        assert_eq!(
            evaluate_break_expiry(&running, ClockStyle::Flowtime, 25_000),
            ExpiryCheck::Ignore
        );
        assert_eq!(
            break_expiry_delay(&running, ClockStyle::Flowtime, 25_000),
            None
        );
    }

    #[tokio::test]
    async fn scheduled_break_expiry_fires_once_at_deadline_and_cancels_on_reset() {
        let slot = Arc::new(TimerSlot::default());
        let fires = Arc::new(AtomicUsize::new(0));

        // Arm a 40ms break and cancel it immediately -> must never fire.
        let fires_cancelled = Arc::clone(&fires);
        schedule_in_slot(&slot, Some(Duration::from_millis(40)), move || async move {
            fires_cancelled.fetch_add(1, Ordering::SeqCst);
        });
        slot.cancel();
        tokio::time::sleep(Duration::from_millis(70)).await;
        assert_eq!(fires.load(Ordering::SeqCst), 0);

        // Simulate an early monotonic wakeup that sees remaining wall-clock time
        // and self-rearms in the same TimerSlot until completion fires once.
        let (done_tx, done_rx) = oneshot::channel();
        let slot_rearm = Arc::clone(&slot);
        let fires_completed = Arc::clone(&fires);
        schedule_in_slot(&slot, Some(Duration::from_millis(15)), move || async move {
            schedule_in_slot(
                &slot_rearm,
                Some(Duration::from_millis(15)),
                move || async move {
                    fires_completed.fetch_add(1, Ordering::SeqCst);
                    let _ = done_tx.send(());
                },
            );
        });
        tokio::time::timeout(Duration::from_secs(1), done_rx)
            .await
            .expect("re-armed break expiry timer must complete")
            .unwrap();
        assert_eq!(fires.load(Ordering::SeqCst), 1);
    }
}
