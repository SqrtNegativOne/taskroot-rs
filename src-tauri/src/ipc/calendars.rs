//! Collection commands; account lifecycle is in `ipc::accounts`.

use tauri::AppHandle;

use crate::error::AppError;
use crate::features::calendar::CalendarComponent;
use crate::ipc_events::StoreChangeScope;

/// # Errors
/// Returns account, MKCALENDAR or discovery failures.
#[tauri::command]
#[specta::specta]
pub async fn create_calendar(
    app: AppHandle,
    display_name: String,
    component: CalendarComponent,
) -> Result<(), AppError> {
    let state = super::session::store_state(&app)?;
    super::accounts::service(&app)?
        .create_calendar(&state, &display_name, component)
        .await?;
    super::session::emit_store_updated(&app, StoreChangeScope::calendars());
    Ok(())
}

/// # Errors
/// Returns unknown/read-only collection or PROPPATCH failures.
#[tauri::command]
#[specta::specta]
pub async fn rename_calendar(
    app: AppHandle,
    href: String,
    display_name: String,
) -> Result<(), AppError> {
    let state = super::session::store_state(&app)?;
    super::accounts::service(&app)?
        .rename_calendar(&state, &href, &display_name)
        .await?;
    super::session::emit_store_updated(&app, StoreChangeScope::calendars());
    Ok(())
}

/// # Errors
/// Returns invalid-color, read-only collection or PROPPATCH failures.
#[tauri::command]
#[specta::specta]
pub async fn set_calendar_color(
    app: AppHandle,
    href: String,
    color: Option<String>,
) -> Result<(), AppError> {
    let state = super::session::store_state(&app)?;
    super::accounts::service(&app)?
        .set_calendar_color(&state, &href, color)
        .await?;
    super::session::emit_store_updated(&app, StoreChangeScope::calendars());
    Ok(())
}

/// # Errors
/// Returns unknown/read-only collection or DELETE failures.
#[tauri::command]
#[specta::specta]
pub async fn delete_calendar(app: AppHandle, href: String) -> Result<(), AppError> {
    let state = super::session::store_state(&app)?;
    super::accounts::service(&app)?
        .delete_calendar(&state, &href)
        .await?;
    super::session::emit_store_updated(&app, StoreChangeScope::all());
    Ok(())
}
