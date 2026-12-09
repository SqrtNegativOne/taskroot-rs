//! Parallel collection pull: fetch every collection concurrently and apply
//! either atomically (warm refresh) or progressively (cold startup).

use tokio::task::JoinSet;

use crate::error::AppError;
use crate::features::calendar::caldav::client::CalDavClient;
use crate::features::calendar::caldav::model::CalendarInfo;

use super::super::model::Store;

/// One collection's fetched resources, held outside the store lock until ready.
pub struct FetchedCollection {
    pub href: String,
    pub resources: Vec<crate::features::calendar::caldav::xml::MultiGetResource>,
}

/// A complete load that has not touched any store yet.
pub struct Fetched {
    pub calendars: Vec<CalendarInfo>,
    pub collections: Vec<FetchedCollection>,
}

/// Replace the store with a fetched snapshot.
pub fn apply(store: &mut Store, fetched: Fetched) {
    store.set_calendars(fetched.calendars);
    apply_full_load(store, fetched.collections);
}

/// Fetch every collection concurrently without touching the store, preserving
/// the original `calendars` ordering in the result.
///
/// # Errors
///
/// Returns the first transport/parse failure; a failed fetch leaves the caller's
/// store untouched because nothing is applied yet.
pub async fn fetch_collections(
    client: &CalDavClient,
    calendars: &[CalendarInfo],
) -> Result<Vec<FetchedCollection>, AppError> {
    if calendars.is_empty() {
        return Ok(Vec::new());
    }

    let mut set = JoinSet::new();
    for (idx, calendar) in calendars.iter().enumerate() {
        let client = client.clone();
        let href = calendar.href.clone();
        set.spawn(async move {
            let resources = client.fetch_resources(&href).await?;
            Ok::<_, AppError>((idx, FetchedCollection { href, resources }))
        });
    }

    let mut slots: Vec<Option<FetchedCollection>> = (0..calendars.len()).map(|_| None).collect();
    while let Some(joined) = set.join_next().await {
        let (idx, collection) = joined
            .map_err(|error| AppError::Internal(format!("Collection fetch task panicked: {error}")))??;
        if let Some(slot) = slots.get_mut(idx) {
            *slot = Some(collection);
        }
    }

    Ok(slots.into_iter().flatten().collect())
}

/// Replace the store contents with a fully fetched set of collections.
pub fn apply_full_load(store: &mut Store, fetched: Vec<FetchedCollection>) {
    store.clear_resources();
    for collection in fetched {
        apply_collection_resources(store, collection);
    }
}

/// Merge one collection's fetched resources into the store (used for progressive
/// cold-start loading and inside [`apply_full_load`]).
pub fn apply_collection_resources(store: &mut Store, collection: FetchedCollection) {
    for resource in collection.resources {
        let Some(raw) = resource.calendar_data else {
            continue;
        };
        if let Err(error) = store.set_resource(
            &resource.href,
            &collection.href,
            resource.etag.as_deref(),
            &raw,
        ) {
            eprintln!("Skipping unparseable resource {}: {error}", resource.href);
        }
    }
}

/// Fetch every collection and replace the in-memory resource map.
///
/// The fetched resources are collected before the map is swapped, so a failed
/// fetch leaves the previous contents untouched. Callers that hold the store
/// behind a lock should call [`fetch_collections`] first and [`apply_full_load`]
/// afterwards, so the lock is not held during network I/O.
///
/// # Errors
///
/// Returns the first transport/parse failure; a malformed single resource is
/// logged and skipped rather than aborting the whole load.
pub async fn full_load(store: &mut Store, client: &CalDavClient) -> Result<(), AppError> {
    let fetched = fetch_collections(client, &store.calendars).await?;
    apply_full_load(store, fetched);
    Ok(())
}
