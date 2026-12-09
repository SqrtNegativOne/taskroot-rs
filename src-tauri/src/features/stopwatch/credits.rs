//! Stopwatch work-time crediting, focus hydration, and account-transition flush.
//!
//! Pure async coordinator below `ipc/`: never imports Tauri, `ipc`, or `bootstrap`.

use std::collections::BTreeMap;
use std::time::Duration;

use crate::error::AppError;
use crate::features::calendar::{ops, CalDavClient, StoreState, TaskPatch};

use super::history::{StopwatchHistoryEntry, StopwatchHistoryKind};
use super::state::{StopwatchLabelSource, StopwatchManager, StopwatchState};

const EXIT_CREDIT_TIMEOUT: Duration = Duration::from_secs(3);

/// Sum linked work segments per task and round to whole seconds (ignoring
/// breaks, unlinked custom labels, and sub-half-second totals).
#[must_use]
pub fn aggregate_work_seconds(entries: &[StopwatchHistoryEntry]) -> BTreeMap<String, i32> {
    let mut totals_ms: BTreeMap<&str, u64> = BTreeMap::new();
    for entry in entries {
        if entry.kind != StopwatchHistoryKind::Work || entry.duration_ms == 0 {
            continue;
        }
        let Some(task_id) = entry.task_id.as_deref() else {
            continue;
        };
        let entry_total = totals_ms.entry(task_id).or_insert(0);
        *entry_total = entry_total.saturating_add(entry.duration_ms);
    }

    let mut seconds = BTreeMap::new();
    for (task_id, total_ms) in totals_ms {
        let rounded = total_ms.saturating_add(500).checked_div(1_000).unwrap_or(0);
        if rounded == 0 {
            continue;
        }
        seconds.insert(
            task_id.to_string(),
            i32::try_from(rounded).unwrap_or(i32::MAX),
        );
    }
    seconds
}

/// Apply aggregated work-second credits onto matching `CalDAV` tasks.
/// Returns `true` if at least one task was updated.
pub async fn apply_time_spent_credits(
    state: &StoreState,
    client: &CalDavClient,
    credits: &BTreeMap<String, i32>,
) -> bool {
    let mut updated_any = false;
    for (task_id, added_secs) in credits {
        let prev = state
            .read(|store| store.task(task_id).map(|task| task.time_spent))
            .await;
        let Some(prev_opt) = prev else {
            continue;
        };
        let prev_secs = prev_opt.unwrap_or(0).max(0);
        let next = prev_secs.saturating_add(*added_secs);
        if let Err(error) = ops::update_task_unrecorded(
            state,
            client,
            task_id,
            &[TaskPatch::TimeSpent(Some(next))],
            None,
        )
        .await
        {
            eprintln!("Failed to credit stopwatch time for task {task_id}: {error}");
        } else {
            updated_any = true;
        }
    }
    updated_any
}

/// Credit any linked work segments in `entries` to their `CalDAV` tasks.
pub async fn credit_entries(
    state: &StoreState,
    client: &CalDavClient,
    entries: &[StopwatchHistoryEntry],
) -> bool {
    let credits = aggregate_work_seconds(entries);
    if credits.is_empty() {
        return false;
    }
    apply_time_spent_credits(state, client, &credits).await
}

/// Resolve the focused task's live title from `StoreState` onto `snapshot`.
#[must_use]
pub async fn hydrate_task_title(
    state: Option<&StoreState>,
    mut snapshot: StopwatchState,
) -> StopwatchState {
    if snapshot.label_source != StopwatchLabelSource::Task {
        snapshot.task_title = None;
        return snapshot;
    }
    let Some(task_id) = snapshot.task_id.as_deref() else {
        snapshot.task_title = None;
        return snapshot;
    };
    snapshot.task_title = match state {
        Some(store_state) => {
            store_state
                .read(|store| store.task(task_id).map(|task| task.title.clone()))
                .await
        }
        None => None,
    };
    snapshot
}

/// Flush and clear the current account's task focus, crediting any closed work
/// segments against the **outgoing** `state` and `client` before the account
/// transition mutates or clears the store.
///
/// Returns `(cleared_state, store_updated)` when a task focus was cleared.
///
/// # Errors
///
/// Propagates stopwatch lock/clock errors.
pub async fn clear_account_focus(
    manager: &StopwatchManager,
    state: Option<&StoreState>,
    client: Option<&CalDavClient>,
) -> Result<Option<(StopwatchState, bool)>, AppError> {
    let snapshot = manager.snapshot()?;
    let Some(task_id) = snapshot.task_id else {
        return Ok(None);
    };
    let Some(transition) = manager.clear_task_if(&task_id)? else {
        return Ok(None);
    };
    let cleared = hydrate_task_title(state, transition.state).await;
    let credited = match (state, client) {
        (Some(store), Some(caldav)) => credit_entries(store, caldav, &transition.entries).await,
        _ => false,
    };
    Ok(Some((cleared, credited)))
}

/// Flush running work on exit and attempt to credit it within `EXIT_CREDIT_TIMEOUT`.
pub async fn flush_and_credit_on_exit(
    manager: &StopwatchManager,
    state: Option<&StoreState>,
    client: Option<&CalDavClient>,
) -> Option<(StopwatchState, bool)> {
    let Ok(transition) = manager.flush_for_exit() else {
        return None;
    };
    let hydrated = hydrate_task_title(state, transition.state).await;
    let credited = match (state, client) {
        (Some(store), Some(caldav)) if !transition.entries.is_empty() => {
            tokio::time::timeout(
                EXIT_CREDIT_TIMEOUT,
                credit_entries(store, caldav, &transition.entries),
            )
            .await
            .unwrap_or(false)
        }
        _ => false,
    };
    Some((hydrated, credited))
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use wiremock::matchers::{body_string_contains, header, method, path};
    use wiremock::{Mock, ResponseTemplate};

    use super::*;
    use crate::features::calendar::account::{
        Account, AccountProfile, AccountRegistry, AccountRepository, AccountService,
        CredentialStore, JsonAccountRepository,
    };
    use crate::features::calendar::{CalendarComponent, CalendarInfo, HttpClient, Store};
    use crate::features::stopwatch::state::{current_epoch_millis, StopwatchPhase};
    use crate::test_support::caldav::start_server;

    const TASK_COLLECTION: &str = "/cal/tasks/";

    fn work_entry(task_id: Option<&str>, duration_ms: u64) -> StopwatchHistoryEntry {
        StopwatchHistoryEntry {
            kind: StopwatchHistoryKind::Work,
            task_id: task_id.map(ToString::to_string),
            label: "Work".to_string(),
            label_source: if task_id.is_some() {
                StopwatchLabelSource::Task
            } else {
                StopwatchLabelSource::Custom
            },
            started_at: 1_000,
            ended_at: 1_000_u64.saturating_add(duration_ms),
            duration_ms,
        }
    }

    fn break_entry(task_id: Option<&str>, duration_ms: u64) -> StopwatchHistoryEntry {
        StopwatchHistoryEntry {
            kind: StopwatchHistoryKind::Break,
            ..work_entry(task_id, duration_ms)
        }
    }

    #[test]
    fn aggregates_work_per_task_skips_breaks_unlinked_and_sub_half_second() {
        let entries = vec![
            work_entry(Some("t1"), 400),
            work_entry(Some("t1"), 1_200), // sums to 1600 ms -> rounds to 2s
            work_entry(Some("t2"), 499),   // < 500 ms -> skipped
            work_entry(Some("t3"), 500),   // 500 ms -> rounds to 1s
            work_entry(None, 30_000),      // custom/unlinked -> ignored
            break_entry(Some("t1"), 60_000), // break -> ignored
        ];

        let credits = aggregate_work_seconds(&entries);

        assert_eq!(credits.get("t1"), Some(&2));
        assert_eq!(credits.get("t2"), None);
        assert_eq!(credits.get("t3"), Some(&1));
        assert_eq!(credits.len(), 2);
    }

    #[tokio::test]
    async fn credits_accumulate_onto_existing_task_time_spent_over_caldav() {
        const HREF: &str = "/cal/tasks/t1.ics";
        const INITIAL: &str = "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nBEGIN:VTODO\r\nUID:t1\r\nSUMMARY:Focus task\r\nX-TASKROOT-TIME-SPENT:120\r\nX-APPLE-SORT-ORDER:77\r\nEND:VTODO\r\nEND:VCALENDAR\r\n";

        let (server, client) = start_server().await;
        Mock::given(method("PUT"))
            .and(path(HREF))
            .and(header("if-match", "\"v1\""))
            .respond_with(ResponseTemplate::new(204).insert_header("ETag", "\"v2\""))
            .expect(1)
            .mount(&server)
            .await;

        let mut store = Store::new();
        store.calendars = vec![CalendarInfo {
            href: TASK_COLLECTION.to_string(),
            display_name: "Tasks".to_string(),
            component: CalendarComponent::VTodo,
            writable: true,
            ..CalendarInfo::default()
        }];
        store
            .set_resource(HREF, TASK_COLLECTION, Some("\"v1\""), INITIAL)
            .unwrap();
        let state = StoreState::new(store);

        let credits = aggregate_work_seconds(&[
            work_entry(Some("t1"), 45_600), // 46s
            work_entry(Some("missing-task"), 10_000),
        ]);
        let updated = apply_time_spent_credits(&state, &client, &credits).await;

        assert!(updated);
        let task = state.read(|s| s.task("t1").unwrap().clone()).await;
        assert_eq!(task.time_spent, Some(166));
        let raw = state
            .read(|s| s.resources.get(HREF).unwrap().raw.clone())
            .await;
        assert!(raw.contains("X-TASKROOT-TIME-SPENT:166"), "{raw}");
        assert!(raw.contains("X-APPLE-SORT-ORDER:77"), "{raw}");
    }

    #[tokio::test]
    async fn pre_switch_clear_account_focus_credits_outgoing_account_before_store_swap() {
        struct StaticCreds;
        impl CredentialStore for StaticCreds {
            fn load(&self, _id: &str) -> Result<Option<String>, AppError> {
                Ok(Some("pw".to_string()))
            }
            fn save(&self, _id: &str, _password: &str) -> Result<(), AppError> {
                Ok(())
            }
            fn delete(&self, _id: &str) -> Result<(), AppError> {
                Ok(())
            }
        }

        const HREF: &str = "/cal/tasks/t1.ics";
        const INITIAL: &str = "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nBEGIN:VTODO\r\nUID:t1\r\nSUMMARY:Outgoing task\r\nX-TASKROOT-TIME-SPENT:120\r\nEND:VTODO\r\nEND:VCALENDAR\r\n";

        let (outgoing_server, _) = start_server().await;
        Mock::given(method("PUT"))
            .and(path(HREF))
            .and(header("if-match", "\"v1\""))
            .and(body_string_contains("X-TASKROOT-TIME-SPENT:12"))
            .respond_with(ResponseTemplate::new(204).insert_header("ETag", "\"v2\""))
            .expect(1)
            .mount(&outgoing_server)
            .await;

        let dir = tempfile::tempdir().unwrap();
        let repo = Arc::new(JsonAccountRepository::new(dir.path().to_path_buf()));
        repo.write(&AccountRegistry {
            active_id: Some("acct-a".to_string()),
            profiles: vec![AccountProfile {
                id: "acct-a".to_string(),
                account: Account {
                    server_url: outgoing_server.uri(),
                    username: "me".to_string(),
                    principal_href: "/me/".to_string(),
                    home_href: "/cal/".to_string(),
                    calendars: vec![CalendarInfo {
                        href: TASK_COLLECTION.to_string(),
                        display_name: "Tasks".to_string(),
                        component: CalendarComponent::VTodo,
                        writable: true,
                        ..CalendarInfo::default()
                    }],
                },
            }],
        })
        .unwrap();
        let accounts =
            AccountService::new(repo, Arc::new(StaticCreds), HttpClient::new().unwrap());

        let mut store = Store::new();
        store.calendars = vec![CalendarInfo {
            href: TASK_COLLECTION.to_string(),
            display_name: "Tasks".to_string(),
            component: CalendarComponent::VTodo,
            writable: true,
            ..CalendarInfo::default()
        }];
        store
            .set_resource(HREF, TASK_COLLECTION, Some("\"v1\""), INITIAL)
            .unwrap();
        let state = StoreState::new(store);

        let manager = StopwatchManager::load(dir.path());
        let now = current_epoch_millis().unwrap();
        manager.set_state_for_test(StopwatchState {
            phase: StopwatchPhase::Running,
            work_running_since: Some(now.saturating_sub(3_000)),
            task_id: Some("t1".to_string()),
            label: Some("Outgoing task".to_string()),
            label_source: StopwatchLabelSource::Task,
            ..StopwatchState::default()
        });

        // Flush and credit against the outgoing account BEFORE disconnecting.
        let outgoing_lease = accounts.client().await.unwrap();
        let outcome = clear_account_focus(&manager, Some(&state), Some(&outgoing_lease))
            .await
            .unwrap()
            .expect("focused task must be cleared");
        drop(outgoing_lease);

        assert!(outcome.1, "outgoing task must be credited before swap");
        assert_eq!(outcome.0.task_id, None);
        assert_eq!(outcome.0.phase, StopwatchPhase::Paused);

        // Now disconnect clears the store without deadlocking on the dropped lease.
        accounts.disconnect(&state).await.unwrap();
        assert!(state.read(|s| s.resources.is_empty()).await);
    }

    #[tokio::test]
    async fn hydrate_task_title_resolves_live_title_for_task_focus_only() {
        const HREF: &str = "/cal/tasks/t1.ics";
        const RAW: &str = "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nBEGIN:VTODO\r\nUID:t1\r\nSUMMARY:Live Title\r\nEND:VTODO\r\nEND:VCALENDAR\r\n";

        let mut store = Store::new();
        store.set_resource(HREF, TASK_COLLECTION, None, RAW).unwrap();
        let state = StoreState::new(store);

        let task_snap = hydrate_task_title(
            Some(&state),
            StopwatchState {
                task_id: Some("t1".to_string()),
                label: Some("Stale Saved Label".to_string()),
                label_source: StopwatchLabelSource::Task,
                ..StopwatchState::default()
            },
        )
        .await;
        assert_eq!(task_snap.task_title.as_deref(), Some("Live Title"));

        let custom_snap = hydrate_task_title(
            Some(&state),
            StopwatchState {
                label: Some("Deep work".to_string()),
                label_source: StopwatchLabelSource::Custom,
                ..StopwatchState::default()
            },
        )
        .await;
        assert_eq!(custom_snap.task_title, None);
    }
}
