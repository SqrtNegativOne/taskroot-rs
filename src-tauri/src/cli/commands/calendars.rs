//! `lists`, `list-rm`, and `list-merge`.

use crate::error::AppError;
use crate::features::calendar::store::ops;

use super::super::output::print_json;
use super::super::session::open;
use super::resolve_list;

/// # Errors
///
/// Propagates session and output failures.
pub async fn list_calendars() -> Result<(), AppError> {
    let session = open().await?;
    let calendars = session.store.read(|store| store.calendars.clone()).await;
    print_json(&calendars)
}

/// # Errors
///
/// Propagates session, list-resolution and delete failures.
pub async fn remove_list(needle: &str) -> Result<(), AppError> {
    let session = open().await?;
    let (href, _component) = session
        .store
        .read(|store| resolve_list(store, needle))
        .await?;

    session
        .accounts
        .delete_calendar(&session.store, &href)
        .await?;
    print_json(&serde_json::json!({ "deleted": href }))
}

/// # Errors
///
/// Propagates session, list-resolution, merge, and delete failures.
pub async fn merge_list(from: &str, into: &str, keep: bool) -> Result<(), AppError> {
    let session = open().await?;
    let (from_href, into_href) = session
        .store
        .read(|store| {
            let (from_href, _) = resolve_list(store, from)?;
            let (into_href, _) = resolve_list(store, into)?;
            Ok::<_, AppError>((from_href, into_href))
        })
        .await?;

    let client = session.accounts.client().await?;
    let result = ops::merge_collection(&session.store, &client, &from_href, &into_href).await?;
    drop(client);

    if !keep {
        session
            .accounts
            .delete_calendar(&session.store, &from_href)
            .await?;
    }

    print_json(&serde_json::json!({
        "from": result.from,
        "into": result.into,
        "moved": result.moved,
        "deletedSource": !keep,
    }))
}
