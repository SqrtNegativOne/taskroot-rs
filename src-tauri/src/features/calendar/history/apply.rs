//! Replay [`HistoryEntry`] deltas against `CalDAV` and the in-memory [`Store`].

use crate::error::AppError;
use crate::features::calendar::caldav::account::AccountService;
use crate::features::calendar::caldav::client::CalDavClient;
use crate::features::calendar::store::StoreState;

use super::{HistoryChange, UndoOutcome};

/// How undo/redo reaches the `CalDAV` server.
///
/// Production Tauri commands pass [`UndoTarget::Account`] so resource changes
/// lease a client per step while calendar metadata changes can safely take
/// `AccountService`'s write gate without deadlocking against a held lease.
/// Unit tests without an [`AccountService`] can pass [`UndoTarget::Client`].
pub enum UndoTarget<'a> {
    Account(&'a AccountService),
    Client(&'a CalDavClient),
}

#[derive(Clone, Copy)]
enum Direction {
    Undo,
    Redo,
}

/// Undo the most recent recorded mutation under `StoreState::lock_writes()`.
///
/// # Errors
/// Returns [`AppError::Conflict`] if an affected resource was modified
/// externally since the action, or propagates `CalDAV`/storage errors.
pub async fn undo(
    state: &StoreState,
    target: UndoTarget<'_>,
) -> Result<Option<UndoOutcome>, AppError> {
    replay(state, &target, Direction::Undo).await
}

/// Redo the most recently undone mutation under `StoreState::lock_writes()`.
///
/// # Errors
/// Returns [`AppError::Conflict`] if an affected resource was modified
/// externally since the undo, or propagates `CalDAV`/storage errors.
pub async fn redo(
    state: &StoreState,
    target: UndoTarget<'_>,
) -> Result<Option<UndoOutcome>, AppError> {
    replay(state, &target, Direction::Redo).await
}

async fn replay(
    state: &StoreState,
    target: &UndoTarget<'_>,
    direction: Direction,
) -> Result<Option<UndoOutcome>, AppError> {
    let _write_guard = state.lock_writes().await;
    let entry = state.with_history(|history| match direction {
        Direction::Undo => history.pop_undo(),
        Direction::Redo => history.pop_redo(),
    });
    let Some(mut entry) = entry else {
        return Ok(None);
    };

    let result = match direction {
        Direction::Undo => apply_changes_undo(state, target, &mut entry.changes).await,
        Direction::Redo => apply_changes_redo(state, target, &mut entry.changes).await,
    };

    if let Err(error) = result {
        state.with_history(|history| match direction {
            Direction::Undo => history.push_undo_raw(entry),
            Direction::Redo => history.push_redo_raw(entry),
        });
        return Err(error);
    }

    let (tasks, events, calendars) = entry.scope();
    let label = entry.label.clone();
    state.with_history(|history| match direction {
        Direction::Undo => history.push_redo_raw(entry),
        Direction::Redo => history.push_undo_raw(entry),
    });

    Ok(Some(UndoOutcome {
        label,
        tasks,
        events,
        calendars,
    }))
}

async fn apply_changes_undo(
    state: &StoreState,
    target: &UndoTarget<'_>,
    changes: &mut [HistoryChange],
) -> Result<(), AppError> {
    for change in changes.iter_mut().rev() {
        apply_one(state, target, change, Direction::Undo).await?;
    }
    Ok(())
}

async fn apply_changes_redo(
    state: &StoreState,
    target: &UndoTarget<'_>,
    changes: &mut [HistoryChange],
) -> Result<(), AppError> {
    for change in changes.iter_mut() {
        apply_one(state, target, change, Direction::Redo).await?;
    }
    Ok(())
}

async fn apply_one(
    state: &StoreState,
    target: &UndoTarget<'_>,
    change: &mut HistoryChange,
    direction: Direction,
) -> Result<(), AppError> {
    match change {
        HistoryChange::CalendarRename {
            href,
            before_name,
            after_name,
        } => {
            let name = match direction {
                Direction::Undo => before_name.as_str(),
                Direction::Redo => after_name.as_str(),
            };
            apply_calendar_rename(state, target, href, name).await
        }
        HistoryChange::CalendarColor {
            href,
            before_color,
            after_color,
        } => {
            let color = match direction {
                Direction::Undo => before_color.clone(),
                Direction::Redo => after_color.clone(),
            };
            apply_calendar_color(state, target, href, color).await
        }
        other => match target {
            UndoTarget::Account(accounts) => {
                let lease = accounts.client().await?;
                apply_resource_change(state, &lease, other, direction).await
            }
            UndoTarget::Client(client) => {
                apply_resource_change(state, client, other, direction).await
            }
        },
    }
}

async fn apply_resource_change(
    state: &StoreState,
    client: &CalDavClient,
    change: &mut HistoryChange,
    direction: Direction,
) -> Result<(), AppError> {
    match change {
        HistoryChange::ResourceCreate {
            href,
            collection,
            after_raw,
            expected_etag,
        } => match direction {
            Direction::Undo => delete_checked(state, client, href, expected_etag).await,
            Direction::Redo => recreate(state, client, href, collection, after_raw, expected_etag).await,
        },
        HistoryChange::ResourceDelete {
            href,
            collection,
            before_raw,
            expected_etag,
        } => match direction {
            Direction::Undo => recreate(state, client, href, collection, before_raw, expected_etag).await,
            Direction::Redo => delete_checked(state, client, href, expected_etag).await,
        },
        HistoryChange::ResourceUpdate {
            href,
            collection,
            before_raw,
            after_raw,
            expected_etag,
        } => {
            let raw = match direction {
                Direction::Undo => before_raw.as_str(),
                Direction::Redo => after_raw.as_str(),
            };
            replace_checked(state, client, href, collection, raw, expected_etag).await
        }
        HistoryChange::ResourceMove {
            old_href,
            old_collection,
            new_href,
            new_collection,
            before_raw,
            after_raw,
            expected_etag,
        } => match direction {
            Direction::Undo => {
                move_checked(
                    state,
                    client,
                    new_href,
                    old_href,
                    old_collection,
                    before_raw,
                    expected_etag,
                )
                .await
            }
            Direction::Redo => {
                move_checked(
                    state,
                    client,
                    old_href,
                    new_href,
                    new_collection,
                    after_raw,
                    expected_etag,
                )
                .await
            }
        },
        HistoryChange::CalendarRename { .. } | HistoryChange::CalendarColor { .. } => Ok(()),
    }
}

async fn verified_current_etag(
    state: &StoreState,
    href: &str,
    fallback_expected: Option<&str>,
) -> Result<Option<String>, AppError> {
    let current = state
        .read(|store| store.resources.get(href).map(|res| res.etag.clone()))
        .await
        .ok_or_else(|| {
            AppError::Conflict("Cannot undo/redo: the item no longer exists".to_string())
        })?;
    let expected = state.with_history(|history| {
        history
            .expected_etag(href)
            .map(str::to_string)
            .or_else(|| fallback_expected.map(str::to_string))
    });
    if let Some(expected) = expected {
        if current.as_deref() != Some(expected.as_str()) {
            return Err(AppError::Conflict(
                "Cannot undo/redo: the item was modified externally".to_string(),
            ));
        }
    }
    Ok(current)
}

async fn delete_checked(
    state: &StoreState,
    client: &CalDavClient,
    href: &str,
    expected_etag: &mut Option<String>,
) -> Result<(), AppError> {
    let current = verified_current_etag(state, href, expected_etag.as_deref()).await?;
    client.delete_resource(href, current.as_deref()).await?;
    state.write(|store| store.remove_resource(href)).await;
    state.with_history(|history| history.remove_known_etag(href));
    *expected_etag = None;
    Ok(())
}

async fn recreate(
    state: &StoreState,
    client: &CalDavClient,
    href: &str,
    collection: &str,
    raw: &str,
    expected_etag: &mut Option<String>,
) -> Result<(), AppError> {
    let etag = client.put_resource(href, raw, None, true).await?;
    state
        .write(|store| store.set_resource(href, collection, etag.as_deref(), raw))
        .await?;
    state.with_history(|history| history.set_known_etag(href.to_string(), etag.clone()));
    *expected_etag = etag;
    Ok(())
}

async fn replace_checked(
    state: &StoreState,
    client: &CalDavClient,
    href: &str,
    collection: &str,
    raw: &str,
    expected_etag: &mut Option<String>,
) -> Result<(), AppError> {
    let current = verified_current_etag(state, href, expected_etag.as_deref()).await?;
    let new_etag = client
        .put_resource(href, raw, current.as_deref(), false)
        .await?;
    let stored_etag = new_etag.or(current);
    state
        .write(|store| store.set_resource(href, collection, stored_etag.as_deref(), raw))
        .await?;
    state.with_history(|history| history.set_known_etag(href.to_string(), stored_etag.clone()));
    *expected_etag = stored_etag;
    Ok(())
}

async fn move_checked(
    state: &StoreState,
    client: &CalDavClient,
    from_href: &str,
    to_href: &str,
    to_collection: &str,
    target_raw: &str,
    expected_etag: &mut Option<String>,
) -> Result<(), AppError> {
    let current = verified_current_etag(state, from_href, expected_etag.as_deref()).await?;
    let new_etag = client.put_resource(to_href, target_raw, None, true).await?;
    if let Err(error) = client.delete_resource(from_href, current.as_deref()).await {
        let _ = client.delete_resource(to_href, new_etag.as_deref()).await;
        return Err(error);
    }
    state
        .write(|store| {
            store.remove_resource(from_href);
            store.set_resource(to_href, to_collection, new_etag.as_deref(), target_raw)
        })
        .await?;
    state.with_history(|history| {
        history.remove_known_etag(from_href);
        history.set_known_etag(to_href.to_string(), new_etag.clone());
    });
    *expected_etag = new_etag;
    Ok(())
}

async fn apply_calendar_rename(
    state: &StoreState,
    target: &UndoTarget<'_>,
    href: &str,
    name: &str,
) -> Result<(), AppError> {
    match target {
        UndoTarget::Account(accounts) => {
            accounts.rename_calendar_unrecorded(state, href, name).await
        }
        UndoTarget::Client(client) => {
            client.set_display_name(href, name).await?;
            state
                .write(|store| {
                    let mut calendars = store.calendars.clone();
                    if let Some(cal) = calendars.iter_mut().find(|cal| cal.href == href) {
                        cal.display_name = name.to_string();
                    }
                    store.set_calendars(calendars);
                })
                .await;
            Ok(())
        }
    }
}

async fn apply_calendar_color(
    state: &StoreState,
    target: &UndoTarget<'_>,
    href: &str,
    color: Option<String>,
) -> Result<(), AppError> {
    match target {
        UndoTarget::Account(accounts) => {
            accounts
                .set_calendar_color_unrecorded(state, href, color)
                .await
        }
        UndoTarget::Client(client) => {
            client.set_calendar_color(href, color.as_deref()).await?;
            state
                .write(|store| {
                    let mut calendars = store.calendars.clone();
                    if let Some(cal) = calendars.iter_mut().find(|cal| cal.href == href) {
                        cal.color = color;
                    }
                    store.set_calendars(calendars);
                })
                .await;
            Ok(())
        }
    }
}
