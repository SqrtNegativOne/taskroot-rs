//! Task writes: create/update/delete plus the recurring-task completion guard.

use std::time::Instant;

use chrono::Utc;

use crate::error::AppError;
use crate::features::calendar::caldav::client::CalDavClient;
use crate::features::calendar::caldav::model::CalendarComponent;
use crate::features::calendar::domain::{
    apply_task_patches, AppTask, AppTaskStatus, CollectionId, EventTiming, RemoteId, TaskPatch,
};
use crate::features::calendar::history::{HistoryChange, HistoryEntry};
use crate::features::calendar::ics;

use super::super::model::{Resource, Store};
use super::super::state::StoreState;
use super::{
    apply_resource_create, apply_resource_removal, collection_for, delete_with_conflict_retry,
    ensure_source_writable, move_resource, put_with_conflict_retry, require_uid, resource_href,
    writable_calendar, UpdateGuard,
};

/// Create one task resource under the store write lock and record undo history.
///
/// # Errors
///
/// Returns an error for an empty id, a read-only/unknown target collection, or a
/// failed `PUT`.
pub async fn create_task(
    state: &StoreState,
    client: &CalDavClient,
    task: AppTask,
    default_collection: Option<&str>,
) -> Result<AppTask, AppError> {
    let start = Instant::now();
    let _write_guard = state.lock_writes().await;
    let lock_ms = start.elapsed().as_millis();
    let (created, change) = create_task_unlocked(state, client, task, default_collection).await?;
    state.record_history(HistoryEntry::new(
        format!("Create task \"{}\"", short_label(&created.title)),
        vec![change],
    ));
    crate::perf::log(
        "store",
        &format!(
            "create_task lock_wait={lock_ms}ms total={}ms",
            start.elapsed().as_millis()
        ),
    );
    Ok(created)
}

pub(super) async fn create_task_unlocked(
    state: &StoreState,
    client: &CalDavClient,
    mut task: AppTask,
    default_collection: Option<&str>,
) -> Result<(AppTask, HistoryChange), AppError> {
    let (collection, href, raw, base_revision) = state
        .read(|store| {
            let collection = collection_for(
                store,
                CalendarComponent::VTodo,
                task.remote_collection_id.as_ref().map(|id| id.as_str()),
                default_collection,
            )?;
            let uid = task.id.as_str();
            require_uid(uid)?;
            let href = resource_href(&collection.href, uid);
            let raw = ics::create_task_resource(&task)?;
            Ok::<_, AppError>((collection, href, raw, store.revision()))
        })
        .await?;

    let put_start = Instant::now();
    let etag = client.put_resource(&href, &raw, None, true).await?;
    let put_ms = put_start.elapsed().as_millis();

    task.remote_id = Some(RemoteId(href.clone()));
    task.remote_collection_id = Some(CollectionId(collection.href.clone()));
    let store_start = Instant::now();
    state
        .write(|store| {
            apply_resource_create(
                store,
                &href,
                &collection.href,
                base_revision,
                etag.as_deref(),
                &raw,
            )
        })
        .await?;
    crate::perf::log(
        "store",
        &format!(
            "create_task_unlocked put={put_ms}ms store_write={}ms",
            store_start.elapsed().as_millis()
        ),
    );
    let change = HistoryChange::ResourceCreate {
        href,
        collection: collection.href,
        after_raw: raw,
        expected_etag: etag,
    };
    Ok((task, change))
}

/// Apply field `patches` to one task, moving it when its collection changed,
/// and record undo history.
///
/// # Errors
///
/// Returns [`AppError::NotFound`] when the task is not in the store,
/// [`AppError::InvalidInput`] for a read-only target or recurring completion,
/// and propagates transport errors.
pub async fn update_task(
    state: &StoreState,
    client: &CalDavClient,
    id: &str,
    patches: &[TaskPatch],
    default_collection: Option<&str>,
) -> Result<(), AppError> {
    let _write_guard = state.lock_writes().await;
    let (title, change) =
        update_task_unlocked(state, client, id, patches, default_collection).await?;
    let coalesce = format!("task:{id}");
    state.record_history(
        HistoryEntry::new(format!("Update task \"{}\"", short_label(&title)), vec![change])
            .with_coalesce_key(coalesce),
    );
    Ok(())
}

/// Apply field `patches` to one task under `write_lock` without recording undo
/// history (used by automatic background writes such as stopwatch time credits).
///
/// # Errors
///
/// Same errors as [`update_task`].
pub async fn update_task_unrecorded(
    state: &StoreState,
    client: &CalDavClient,
    id: &str,
    patches: &[TaskPatch],
    default_collection: Option<&str>,
) -> Result<(), AppError> {
    let _write_guard = state.lock_writes().await;
    update_task_unlocked(state, client, id, patches, default_collection).await?;
    Ok(())
}

pub(super) async fn update_task_unlocked(
    state: &StoreState,
    client: &CalDavClient,
    id: &str,
    patches: &[TaskPatch],
    default_collection: Option<&str>,
) -> Result<(String, HistoryChange), AppError> {
    let (resource, target, merged, title, base_revision) = state
        .read(|store| {
            let resource = store
                .resource_for_task(id)
                .cloned()
                .ok_or_else(|| AppError::NotFound(format!("task {id}")))?;
            let mut task = find_task_in(&resource, id)?.clone();
            apply_task_patches(&mut task, patches);
            ensure_not_ending_a_series(&resource, &task)?;
            let target = match task.remote_collection_id.as_deref() {
                Some(href) => writable_calendar(store, href, CalendarComponent::VTodo)?,
                None => collection_for(store, CalendarComponent::VTodo, None, default_collection)?,
            };
            if target.href != resource.collection {
                ensure_source_writable(store, &resource.collection)?;
            }
            let merged = ics::write_task_resource(&resource.raw, &task)?;
            Ok::<_, AppError>((resource, target, merged, task.title, store.revision()))
        })
        .await?;

    if target.href != resource.collection {
        let new_href = resource_href(&target.href, id);
        let new_etag = move_resource(
            state,
            client,
            &resource,
            &target.href,
            &new_href,
            &merged,
            base_revision,
        )
        .await?;
        let change = HistoryChange::ResourceMove {
            old_href: resource.href,
            old_collection: resource.collection,
            new_href,
            new_collection: target.href,
            before_raw: resource.raw,
            after_raw: merged,
            expected_etag: new_etag,
        };
        return Ok((title, change));
    }

    let outcome = put_with_conflict_retry(
        state,
        client,
        &resource,
        base_revision,
        merged,
        &format!("task {id}"),
        |fresh| {
            let mut fresh_task = find_task_in(fresh, id)?.clone();
            apply_task_patches(&mut fresh_task, patches);
            ensure_not_ending_a_series(fresh, &fresh_task)?;
            ics::write_task_resource(&fresh.raw, &fresh_task)
        },
    )
    .await?;

    let change = HistoryChange::ResourceUpdate {
        href: resource.href,
        collection: resource.collection,
        before_raw: resource.raw,
        after_raw: outcome.raw,
        expected_etag: outcome.etag,
    };
    Ok((title, change))
}

/// Delete a task resource under the store write lock and record undo history.
///
/// # Errors
///
/// Propagates transport errors from the delete or component rewrite.
pub async fn delete_task(
    state: &StoreState,
    client: &CalDavClient,
    id: &str,
) -> Result<(), AppError> {
    let _write_guard = state.lock_writes().await;
    let plan = state
        .read(|store| {
            let Some(resource) = store.resource_for_task(id).cloned() else {
                return Ok::<_, AppError>(None);
            };
            ensure_source_writable(store, &resource.collection)?;
            let Some(task) = resource
                .as_tasks()
                .and_then(|tasks| tasks.iter().find(|task| task.id.as_str() == id))
                .cloned()
            else {
                return Ok(None);
            };
            let rewritten = ics::delete_task_component(&resource.raw, &task)?;
            Ok(Some((resource, task.title, rewritten, store.revision())))
        })
        .await?;

    let Some((resource, title, rewritten, base_revision)) = plan else {
        return Ok(());
    };

    let change = if let Some(raw) = rewritten {
        let outcome = put_with_conflict_retry(
            state,
            client,
            &resource,
            base_revision,
            raw,
            &format!("task {id}"),
            |fresh| {
                let fresh_task = find_task_in(fresh, id)?;
                ics::delete_task_component(&fresh.raw, fresh_task)?
                    .ok_or_else(|| AppError::NotFound(format!("task {id}")))
            },
        )
        .await?;
        HistoryChange::ResourceUpdate {
            href: resource.href,
            collection: resource.collection,
            before_raw: resource.raw,
            after_raw: outcome.raw,
            expected_etag: outcome.etag,
        }
    } else {
        let deleted_etag = delete_with_conflict_retry(client, &resource).await?;
        state
            .write(|store| {
                apply_resource_removal(
                    store,
                    &resource.href,
                    UpdateGuard {
                        base_revision,
                        initial_etag: resource.etag.as_deref(),
                        committed_from_etag: deleted_etag.as_deref(),
                    },
                );
            })
            .await;
        HistoryChange::ResourceDelete {
            href: resource.href,
            collection: resource.collection,
            before_raw: resource.raw,
            expected_etag: None,
        }
    };

    state.record_history(HistoryEntry::new(
        format!("Delete task \"{}\"", short_label(&title)),
        vec![change],
    ));
    Ok(())
}

/// Ids of open tasks whose linked event has already ended.
#[must_use]
pub fn past_due_task_ids(store: &Store) -> Vec<String> {
    let now = Utc::now();
    let events = store.events();
    store
        .tasks()
        .into_iter()
        .filter(|task| !matches!(task.status, Some(AppTaskStatus::Done)))
        .filter(|task| {
            events.iter().any(|event| {
                event
                    .task_id
                    .as_ref()
                    .is_some_and(|id| id.as_str() == task.id.as_str())
                    && EventTiming::from_event(event).is_some_and(|timing| match timing {
                        EventTiming::Timed { end, .. } => end < now,
                        EventTiming::AllDay { .. } => false,
                    })
            })
        })
        .map(|task| task.id.to_string())
        .collect()
}

fn find_task_in<'a>(resource: &'a Resource, id: &str) -> Result<&'a AppTask, AppError> {
    resource
        .as_tasks()
        .and_then(|tasks| tasks.iter().find(|task| task.id.as_str() == id))
        .ok_or_else(|| AppError::NotFound(format!("task {id}")))
}

fn ensure_not_ending_a_series(resource: &Resource, task: &AppTask) -> Result<(), AppError> {
    if task.status != Some(AppTaskStatus::Done) {
        return Ok(());
    }
    let Some(previous) = resource
        .as_tasks()
        .and_then(|tasks| tasks.iter().find(|candidate| candidate.id == task.id))
    else {
        return Ok(());
    };
    let repeats = previous.rrule.is_some() || task.rrule.is_some();
    if !repeats || previous.status == Some(AppTaskStatus::Done) {
        return Ok(());
    }
    Err(AppError::InvalidInput(format!(
        "task {} repeats; completing it would end the series for every client",
        task.id
    )))
}

pub(super) fn short_label(title: &str) -> String {
    let trimmed = title.trim();
    if trimmed.is_empty() {
        return "Untitled".to_string();
    }
    let truncated: String = trimmed.chars().take(32).collect();
    if trimmed.chars().count() > 32 {
        format!("{truncated}…")
    } else {
        truncated
    }
}
