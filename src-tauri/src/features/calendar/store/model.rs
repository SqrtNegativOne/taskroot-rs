//! The in-memory `CalDAV` resource store.
//!
//! Radicale is the source of truth; this map is the view every command reads and
//! edits mutate before the resource is `PUT` back. Nothing is cached on disk: a
//! startup or Refresh load fills the map from the server.

use std::collections::{BTreeMap, BTreeSet};

use crate::error::AppError;
use crate::features::calendar::caldav::model::{CalendarComponent, CalendarInfo};
use crate::features::calendar::domain::{AppEvent, AppTask};

use super::index::LookupIndex;

#[derive(Debug, Clone)]
pub enum ResourceItems {
    Events(Vec<AppEvent>),
    Tasks(Vec<AppTask>),
}

#[derive(Debug, Clone)]
pub struct Resource {
    pub href: String,
    pub collection: String,
    pub etag: Option<String>,
    pub raw: String,
    pub items: ResourceItems,
}

impl Resource {
    #[must_use]
    pub fn as_events(&self) -> Option<&[AppEvent]> {
        match &self.items {
            ResourceItems::Events(events) => Some(events),
            ResourceItems::Tasks(_) => None,
        }
    }

    #[must_use]
    pub fn as_tasks(&self) -> Option<&[AppTask]> {
        match &self.items {
            ResourceItems::Tasks(tasks) => Some(tasks),
            ResourceItems::Events(_) => None,
        }
    }
}

#[derive(Default)]
pub struct Store {
    pub resources: BTreeMap<String, Resource>,
    pub calendars: Vec<CalendarInfo>,
    index: LookupIndex,
    /// Changes whenever the resource map or calendar list changes. A load that
    /// fetched outside the lock compares this before applying its snapshot, so
    /// it cannot overwrite an edit that landed while it was waiting on the
    /// network.
    pub(crate) revision: u64,
}

impl Store {
    /// Create an empty store; the resource map is filled from `CalDAV` by the caller.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// A monotonically changing marker for the current resource map.
    #[must_use]
    pub const fn revision(&self) -> u64 {
        self.revision
    }

    const fn bump_revision(&mut self) {
        self.revision = self.revision.wrapping_add(1);
    }

    /// Drop every resource, recording the change for in-flight loads.
    pub fn clear_resources(&mut self) {
        self.resources.clear();
        self.index.clear();
        self.bump_revision();
    }

    /// Replace the discovered calendar list, recording the change for in-flight loads.
    pub fn set_calendars(&mut self, calendars: Vec<CalendarInfo>) {
        self.calendars = calendars;
        self.bump_revision();
    }

    /// Drop every resource belonging to `collection`, recording the change for in-flight loads.
    pub fn remove_collection_resources(&mut self, collection: &str) {
        let removed_hrefs: Vec<String> = self
            .resources
            .iter()
            .filter(|(_, resource)| resource.collection == collection)
            .map(|(href, _)| href.clone())
            .collect();
        if removed_hrefs.is_empty() {
            return;
        }
        for href in removed_hrefs {
            if let Some(removed) = self.resources.remove(&href) {
                self.index.unindex(&href, &removed.items);
            }
        }
        self.bump_revision();
    }

    /// Replace (or insert) one resource and re-parse its components.
    ///
    /// # Errors
    ///
    /// Returns an error if the ICS body cannot be parsed.
    pub fn set_resource(
        &mut self,
        href: &str,
        collection: &str,
        etag: Option<&str>,
        raw: &str,
    ) -> Result<(), AppError> {
        let items = parse_items(raw, href, collection)?;
        self.put_parsed_resource(Resource {
            href: href.to_string(),
            collection: collection.to_string(),
            etag: etag.map(str::to_string),
            raw: raw.to_string(),
            items,
        });
        Ok(())
    }

    fn put_parsed_resource(&mut self, resource: Resource) {
        let href = resource.href.clone();
        if let Some(previous) = self.resources.remove(&href) {
            self.index.unindex(&href, &previous.items);
        }
        self.index.index(&href, &resource.items);
        self.resources.insert(href, resource);
        self.bump_revision();
    }

    /// Insert a pre-built resource in tests while keeping secondary indexes in sync.
    #[cfg(test)]
    pub fn insert_resource(&mut self, resource: Resource) {
        self.put_parsed_resource(resource);
    }

    pub fn remove_resource(&mut self, href: &str) {
        if let Some(removed) = self.resources.remove(href) {
            self.index.unindex(href, &removed.items);
            self.bump_revision();
        }
    }

    #[must_use]
    pub fn resource_for_event(&self, id: &str) -> Option<&Resource> {
        self.resources.get(self.index.event_href(id)?)
    }

    #[must_use]
    pub fn resource_for_task(&self, id: &str) -> Option<&Resource> {
        self.resources.get(self.index.task_href(id)?)
    }

    #[must_use]
    pub fn event(&self, id: &str) -> Option<&AppEvent> {
        self.resource_for_event(id)?
            .as_events()?
            .iter()
            .find(|event| event.id.as_str() == id)
    }

    #[must_use]
    pub fn task(&self, id: &str) -> Option<&AppTask> {
        self.resource_for_task(id)?
            .as_tasks()?
            .iter()
            .find(|task| task.id.as_str() == id)
    }

    #[must_use]
    pub fn events(&self) -> Vec<AppEvent> {
        self.resources
            .values()
            .filter_map(Resource::as_events)
            .flatten()
            .cloned()
            .collect()
    }

    #[must_use]
    pub fn tasks(&self) -> Vec<AppTask> {
        self.resources
            .values()
            .filter_map(Resource::as_tasks)
            .flatten()
            .cloned()
            .collect()
    }

    /// Every distinct tag name in the store, sorted, for the filter pickers.
    #[must_use]
    pub fn tag_names(&self) -> Vec<String> {
        let mut names = BTreeSet::new();
        for resource in self.resources.values() {
            match &resource.items {
                ResourceItems::Events(events) => {
                    for event in events {
                        if let Some(tags) = &event.tags {
                            names.extend(tags.iter().map(|tag| tag.name.clone()));
                        }
                    }
                }
                ResourceItems::Tasks(tasks) => {
                    for task in tasks {
                        if let Some(tags) = &task.tags {
                            names.extend(tags.iter().map(|tag| tag.name.clone()));
                        }
                    }
                }
            }
        }
        names.into_iter().collect()
    }

    #[must_use]
    pub fn calendar(&self, href: &str) -> Option<&CalendarInfo> {
        self.calendars.iter().find(|calendar| calendar.href == href)
    }

    /// The collection a new resource of `component` should target: the requested
    /// href when it is writable and of the right component, otherwise the
    /// configured default list, otherwise the first writable collection of that
    /// component.
    #[must_use]
    pub fn default_calendar(
        &self,
        component: CalendarComponent,
        requested: Option<&str>,
        configured_default: Option<&str>,
    ) -> Option<&CalendarInfo> {
        if let Some(requested) = requested {
            if let Some(calendar) = self.calendar(requested) {
                if calendar.writable && calendar.component == component {
                    return Some(calendar);
                }
            }
        }
        if let Some(configured) = configured_default.filter(|href| !href.is_empty()) {
            if let Some(calendar) = self.calendar(configured) {
                if calendar.writable && calendar.component == component {
                    return Some(calendar);
                }
            }
        }
        self.calendars
            .iter()
            .find(|calendar| calendar.writable && calendar.component == component)
    }
}

pub(super) fn parse_items(
    raw: &str,
    href: &str,
    collection: &str,
) -> Result<ResourceItems, AppError> {
    if raw.contains("BEGIN:VTODO") && !raw.contains("BEGIN:VEVENT") {
        return Ok(ResourceItems::Tasks(
            crate::features::calendar::ics::read_task_resource(raw, href, collection)?,
        ));
    }
    Ok(ResourceItems::Events(
        crate::features::calendar::ics::read_event_resource(raw, href, collection)?,
    ))
}
