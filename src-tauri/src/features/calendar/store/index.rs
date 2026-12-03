//! Secondary `id -> resource href` lookup indexes maintained by [`super::Store`].

use std::collections::HashMap;

use super::model::ResourceItems;

#[derive(Default)]
pub(super) struct LookupIndex {
    event_hrefs: HashMap<String, String>,
    task_hrefs: HashMap<String, String>,
}

impl LookupIndex {
    pub(super) fn index(&mut self, href: &str, items: &ResourceItems) {
        match items {
            ResourceItems::Events(events) => {
                for event in events {
                    self.event_hrefs.insert(event.id.0.clone(), href.to_string());
                }
            }
            ResourceItems::Tasks(tasks) => {
                for task in tasks {
                    self.task_hrefs.insert(task.id.0.clone(), href.to_string());
                }
            }
        }
    }

    pub(super) fn unindex(&mut self, href: &str, items: &ResourceItems) {
        match items {
            ResourceItems::Events(events) => {
                for event in events {
                    if self
                        .event_hrefs
                        .get(event.id.as_str())
                        .is_some_and(|mapped| mapped == href)
                    {
                        self.event_hrefs.remove(event.id.as_str());
                    }
                }
            }
            ResourceItems::Tasks(tasks) => {
                for task in tasks {
                    if self
                        .task_hrefs
                        .get(task.id.as_str())
                        .is_some_and(|mapped| mapped == href)
                    {
                        self.task_hrefs.remove(task.id.as_str());
                    }
                }
            }
        }
    }

    pub(super) fn clear(&mut self) {
        self.event_hrefs.clear();
        self.task_hrefs.clear();
    }

    #[must_use]
    pub(super) fn event_href(&self, id: &str) -> Option<&str> {
        self.event_hrefs.get(id).map(String::as_str)
    }

    #[must_use]
    pub(super) fn task_href(&self, id: &str) -> Option<&str> {
        self.task_hrefs.get(id).map(String::as_str)
    }
}
