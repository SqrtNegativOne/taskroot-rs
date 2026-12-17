//! Merge all resources from one collection into another of the same component type.

use std::collections::BTreeSet;

use serde::Serialize;

use crate::error::AppError;
use crate::features::calendar::caldav::client::CalDavClient;
use crate::features::calendar::history::{HistoryChange, HistoryEntry};

use super::super::model::{Resource, ResourceItems, Store};
use super::super::state::StoreState;
use super::{move_resource, writable_calendar};

/// Summary returned by [`merge_collection`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MergeCollectionResult {
    pub from: String,
    pub into: String,
    pub moved: usize,
}

struct MergePlan {
    moves: Vec<(Resource, String)>,
    from_name: String,
    into_name: String,
}

/// Move every resource from `from_href` into `into_href`, preserving raw `.ics`
/// bytes verbatim. Validates compatibility and checks for filename/UID
/// collisions before issuing any `CalDAV` writes.
///
/// # Errors
///
/// Returns [`AppError::NotFound`] if either collection is missing,
/// [`AppError::InvalidInput`] if they are the same collection, read-only, or
/// hold different component types, [`AppError::Conflict`] if any resource href
/// or item UID already exists in the target collection, and propagates
/// transport errors.
pub async fn merge_collection(
    state: &StoreState,
    client: &CalDavClient,
    from_href: &str,
    into_href: &str,
) -> Result<MergeCollectionResult, AppError> {
    let _write_guard = state.lock_writes().await;

    let plan = state
        .read(|store| plan_merge(store, from_href, into_href))
        .await?;

    let mut changes = Vec::with_capacity(plan.moves.len());
    for (resource, new_href) in &plan.moves {
        let base_revision = state.read(Store::revision).await;
        let new_etag = move_resource(
            state,
            client,
            resource,
            into_href,
            new_href,
            &resource.raw,
            base_revision,
        )
        .await?;
        changes.push(HistoryChange::ResourceMove {
            old_href: resource.href.clone(),
            old_collection: resource.collection.clone(),
            new_href: new_href.clone(),
            new_collection: into_href.to_string(),
            before_raw: resource.raw.clone(),
            after_raw: resource.raw.clone(),
            expected_etag: new_etag,
        });
    }

    let moved = changes.len();
    if !changes.is_empty() {
        state.record_history(HistoryEntry::new(
            format!("Merge \"{}\" into \"{}\"", plan.from_name, plan.into_name),
            changes,
        ));
    }

    Ok(MergeCollectionResult {
        from: from_href.to_string(),
        into: into_href.to_string(),
        moved,
    })
}

fn plan_merge(store: &Store, from_href: &str, into_href: &str) -> Result<MergePlan, AppError> {
    if from_href == into_href {
        return Err(AppError::InvalidInput(
            "cannot merge a list into itself".to_string(),
        ));
    }

    let source = store
        .calendar(from_href)
        .ok_or_else(|| AppError::NotFound(format!("calendar {from_href}")))?;
    if !source.writable {
        return Err(AppError::InvalidInput(
            "the source calendar is read-only".to_string(),
        ));
    }
    let target = writable_calendar(store, into_href, source.component)?;

    let mut target_hrefs = BTreeSet::new();
    let mut target_uids = BTreeSet::new();
    for resource in store.resources.values() {
        if resource.collection == into_href {
            target_hrefs.insert(resource.href.as_str());
            for uid in resource_uids(resource) {
                target_uids.insert(uid);
            }
        }
    }

    let mut plan = Vec::new();
    for resource in store.resources.values() {
        if resource.collection != from_href {
            continue;
        }
        let new_href = destination_href(into_href, &resource.href)?;
        if target_hrefs.contains(new_href.as_str()) {
            return Err(AppError::Conflict(format!(
                "target list already contains resource {new_href}"
            )));
        }
        for uid in resource_uids(resource) {
            if target_uids.contains(uid) {
                return Err(AppError::Conflict(format!(
                    "target list already contains item {uid}"
                )));
            }
        }
        plan.push((resource.clone(), new_href));
    }

    Ok(MergePlan {
        moves: plan,
        from_name: source.display_name.clone(),
        into_name: target.display_name,
    })
}

fn destination_href(into_href: &str, source_href: &str) -> Result<String, AppError> {
    let basename = source_href
        .rsplit('/')
        .next()
        .filter(|segment| !segment.is_empty())
        .ok_or_else(|| AppError::InvalidInput(format!("invalid resource href {source_href}")))?;
    Ok(format!("{}/{}", into_href.trim_end_matches('/'), basename))
}

fn resource_uids(resource: &Resource) -> Vec<&str> {
    match &resource.items {
        ResourceItems::Tasks(tasks) => tasks.iter().map(|task| task.id.as_str()).collect(),
        ResourceItems::Events(events) => events.iter().map(|event| event.id.as_str()).collect(),
    }
}

#[cfg(test)]
mod tests {
    use wiremock::matchers::{body_string, header, method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    use super::*;
    use crate::features::calendar::caldav::model::{CalendarComponent, CalendarInfo};
    use crate::features::calendar::caldav::transport::HttpClient;

    const TASK_ONE: &str = "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nBEGIN:VTODO\r\nUID:t-1\r\nSUMMARY:Alpha\r\nX-CUSTOM-PROP:keep-me\r\nEND:VTODO\r\nEND:VCALENDAR\r\n";
    const TASK_TWO: &str = "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nBEGIN:VTODO\r\nUID:t-2\r\nSUMMARY:Beta\r\nEND:VTODO\r\nEND:VCALENDAR\r\n";
    const EVENT_ONE: &str = "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nBEGIN:VEVENT\r\nUID:e-1\r\nSUMMARY:Standup\r\nDTSTART:20261217T090000\r\nDTEND:20261217T093000\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";

    async fn start_client() -> (MockServer, CalDavClient) {
        let server = MockServer::start().await;
        let client = CalDavClient::new(&HttpClient::new().unwrap(), &server.uri(), "me", "pw")
            .expect("client");
        (server, client)
    }

    fn cal(href: &str, name: &str, component: CalendarComponent, writable: bool) -> CalendarInfo {
        CalendarInfo {
            href: href.to_string(),
            display_name: name.to_string(),
            component,
            writable,
            ..CalendarInfo::default()
        }
    }

    #[tokio::test]
    async fn merge_moves_all_resources_verbatim_and_updates_store() {
        let (server, client) = start_client().await;
        let mut store = Store::new();
        store.calendars = vec![
            cal("/cal/from/", "From", CalendarComponent::VTodo, true),
            cal("/cal/into/", "Into", CalendarComponent::VTodo, true),
        ];
        store
            .set_resource("/cal/from/t-1.ics", "/cal/from/", Some("\"e1\""), TASK_ONE)
            .unwrap();
        store
            .set_resource("/cal/into/t-2.ics", "/cal/into/", Some("\"e2\""), TASK_TWO)
            .unwrap();
        let state = StoreState::new(store);

        Mock::given(method("PUT"))
            .and(path("/cal/into/t-1.ics"))
            .and(header("If-None-Match", "*"))
            .and(body_string(TASK_ONE))
            .respond_with(ResponseTemplate::new(201).insert_header("ETag", "\"new-e1\""))
            .expect(1)
            .mount(&server)
            .await;
        Mock::given(method("DELETE"))
            .and(path("/cal/from/t-1.ics"))
            .and(header("If-Match", "\"e1\""))
            .respond_with(ResponseTemplate::new(204))
            .expect(1)
            .mount(&server)
            .await;

        let result = merge_collection(&state, &client, "/cal/from/", "/cal/into/")
            .await
            .unwrap();

        assert_eq!(result.moved, 1);
        state
            .read(|s| {
                assert!(!s.resources.contains_key("/cal/from/t-1.ics"));
                let moved = s.resources.get("/cal/into/t-1.ics").unwrap();
                assert_eq!(moved.collection, "/cal/into/");
                assert_eq!(moved.raw, TASK_ONE);
                assert_eq!(moved.etag.as_deref(), Some("\"new-e1\""));
                assert_eq!(s.tasks().len(), 2);
            })
            .await;
    }

    #[tokio::test]
    async fn merge_rejects_self_mismatch_readonly_and_uid_conflict_before_writing() {
        let (server, client) = start_client().await;
        let mut store = Store::new();
        store.calendars = vec![
            cal("/cal/from/", "From", CalendarComponent::VTodo, true),
            cal("/cal/into/", "Into", CalendarComponent::VTodo, true),
            cal("/cal/events/", "Events", CalendarComponent::VEvent, true),
            cal("/cal/ro/", "RO", CalendarComponent::VTodo, false),
        ];
        store
            .set_resource("/cal/from/t-1.ics", "/cal/from/", Some("\"e1\""), TASK_ONE)
            .unwrap();
        store
            .set_resource("/cal/into/alt-name.ics", "/cal/into/", Some("\"e2\""), TASK_ONE)
            .unwrap();
        store
            .set_resource("/cal/events/e-1.ics", "/cal/events/", Some("\"ev\""), EVENT_ONE)
            .unwrap();
        let state = StoreState::new(store);

        assert!(matches!(
            merge_collection(&state, &client, "/cal/from/", "/cal/from/").await,
            Err(AppError::InvalidInput(_))
        ));
        assert!(matches!(
            merge_collection(&state, &client, "/cal/from/", "/cal/events/").await,
            Err(AppError::InvalidInput(_))
        ));
        assert!(matches!(
            merge_collection(&state, &client, "/cal/ro/", "/cal/into/").await,
            Err(AppError::InvalidInput(_))
        ));
        assert!(matches!(
            merge_collection(&state, &client, "/cal/from/", "/cal/ro/").await,
            Err(AppError::InvalidInput(_))
        ));
        assert!(matches!(
            merge_collection(&state, &client, "/cal/from/", "/cal/into/").await,
            Err(AppError::Conflict(_))
        ));
        assert!(server.received_requests().await.unwrap().is_empty());
    }
}
