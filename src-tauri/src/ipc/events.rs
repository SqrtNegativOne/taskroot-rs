use crate::error::AppError;
use crate::features::calendar::ops;
use crate::features::calendar::{
    AppCalendar, AppEvent, AppTask, CalendarDateTime, EventPatch, EventScope,
};
use crate::ipc::session::{
    app_calendar, client_for, emit_store_updated, settings_state, store_state,
};
use crate::ipc_events::StoreChangeScope;

/// # Errors
///
/// Returns an error when the account/store is unavailable or the `CalDAV` write
/// fails. The row is never kept locally on failure.
#[tauri::command]
#[specta::specta]
pub async fn create_event(app: tauri::AppHandle, event: AppEvent) -> Result<(), AppError> {
    let client = client_for(&app).await?;
    let state = store_state(&app)?;
    let default_list = settings_state(&app)?.default_event_list().await;
    ops::create_event(&state, &client, event, default_list.as_deref()).await?;
    emit_store_updated(&app, StoreChangeScope::events());
    Ok(())
}

/// # Errors
///
/// Returns an error when the event is missing or the `CalDAV` write fails.
#[tauri::command]
#[specta::specta]
pub async fn update_event(
    app: tauri::AppHandle,
    id: String,
    patches: Vec<EventPatch>,
) -> Result<(), AppError> {
    let client = client_for(&app).await?;
    let state = store_state(&app)?;
    let default_list = settings_state(&app)?.default_event_list().await;
    ops::update_event(&state, &client, &id, &patches, default_list.as_deref()).await?;
    emit_store_updated(&app, StoreChangeScope::events());
    Ok(())
}

/// Delete one occurrence, the rest of the series, or the whole event.
///
/// `occurrence_start` is the canonical value of the clicked occurrence
/// (`EventInstance::occurrence_start`); it is required for every scope except
/// `all`.
///
/// # Errors
///
/// Returns an error when the `CalDAV` delete or rewrite fails.
#[tauri::command]
#[specta::specta]
pub async fn delete_event(
    app: tauri::AppHandle,
    id: String,
    scope: EventScope,
    occurrence_start: Option<CalendarDateTime>,
) -> Result<(), AppError> {
    let client = client_for(&app).await?;
    let state = store_state(&app)?;
    ops::delete_event(&state, &client, &id, scope, occurrence_start).await?;
    emit_store_updated(&app, StoreChangeScope::events());
    Ok(())
}

/// Move the clicked occurrence or the whole series to a new time.
///
/// # Errors
///
/// Returns an error when the event is missing, the `CalDAV` write fails, or a
/// `following` move is requested (unsupported).
#[tauri::command]
#[specta::specta]
#[allow(clippy::too_many_arguments)]
pub async fn reschedule_event(
    app: tauri::AppHandle,
    id: String,
    start_time: CalendarDateTime,
    end_time: CalendarDateTime,
    is_all_day: bool,
    scope: EventScope,
    occurrence_start: Option<CalendarDateTime>,
    timezone: Option<String>,
) -> Result<(), AppError> {
    let client = client_for(&app).await?;
    let state = store_state(&app)?;
    ops::reschedule_event(
        &state,
        &client,
        ops::Reschedule {
            id,
            start_time,
            end_time,
            is_all_day,
            scope,
            occurrence_start,
            timezone,
        },
    )
    .await?;
    emit_store_updated(&app, StoreChangeScope::events());
    Ok(())
}

/// Convert an event (or one recurring occurrence) into a task as a single
/// serialized, atomically undoable action.
///
/// # Errors
///
/// Returns an error if creating the task or deleting the event fails.
#[tauri::command]
#[specta::specta]
pub async fn convert_event_to_task(
    app: tauri::AppHandle,
    event_id: String,
    scope: EventScope,
    occurrence_start: Option<CalendarDateTime>,
    task: AppTask,
) -> Result<(), AppError> {
    let client = client_for(&app).await?;
    let state = store_state(&app)?;
    let default_list = settings_state(&app)?.default_task_list().await;
    ops::convert_event_to_task(
        &state,
        &client,
        &event_id,
        scope,
        occurrence_start,
        task,
        default_list.as_deref(),
    )
    .await?;
    emit_store_updated(&app, StoreChangeScope::tasks_and_events());
    Ok(())
}

/// The store's discovered calendars, projected for the frontend.
///
/// # Errors
///
/// Returns an error if the store is not initialized.
#[tauri::command]
#[specta::specta]
pub async fn get_active_calendars(
    app: tauri::AppHandle,
) -> Result<Vec<AppCalendar>, AppError> {
    let state = store_state(&app)?;
    Ok(state
        .read(|store| store.calendars.iter().map(app_calendar).collect())
        .await)
}
