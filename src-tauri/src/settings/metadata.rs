//! Setting presentation metadata and the settings-screen schema.
//!
//! Metadata is declared as a plain static table below and checked against
//! `AppSettings::default()` and `SettingPatch` by unit tests so adding a field
//! without metadata fails `cargo nextest run`.

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use specta::Type;

use super::{
    AppSettings, MAX_FOCUS_FEED_PORT, MAX_TRACKER_OPACITY, MIN_BREAK_DIVISOR, MIN_FOCUS_FEED_PORT,
    MIN_PAUSE_MINUTES,
};

/// Control kind rendered by the Settings screen for a [`SettingMeta`] row.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "lowercase")]
pub enum SettingKind {
    Select,
    Checkbox,
    Number,
    Time,
    Calendar,
}

/// One setting's presentation metadata.
///
/// Serialized into the `get_settings_schema` payload. `section` is not serialized:
/// it only routes the setting into the right tab/section during assembly.
#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct SettingMeta {
    pub id: String,
    pub label: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    pub keywords: Vec<String>,
    #[serde(rename = "type")]
    pub kind: SettingKind,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub options: Option<Vec<SettingOption>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub min: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub default_value: Option<Value>,
    #[serde(skip)]
    pub section: &'static str,
}

/// A select option; `value` is JSON so it can be a string or a number.
#[derive(Debug, Clone, Serialize, Type)]
pub struct SettingOption {
    pub value: Value,
    pub label: String,
}

#[derive(Debug, Clone, Serialize, Type)]
pub struct SettingSection {
    pub name: String,
    pub settings: Vec<SettingMeta>,
}

#[derive(Debug, Clone, Serialize, Type)]
pub struct SettingTab {
    pub id: String,
    pub label: String,
    pub sections: Vec<SettingSection>,
}

#[derive(Debug, Clone, Serialize, Type)]
pub struct SettingsSchema {
    pub tabs: Vec<SettingTab>,
}

struct SectionDef {
    key: &'static str,
    tab: &'static str,
    tab_label: &'static str,
    name: &'static str,
}

const SETTING_SECTIONS: &[SectionDef] = &[
    SectionDef {
        key: "app_appearance",
        tab: "appearance",
        tab_label: "Appearance",
        name: "Theme",
    },
    SectionDef {
        key: "plan_calendar",
        tab: "plan_screen",
        tab_label: "Plan screen",
        name: "Calendar",
    },
    SectionDef {
        key: "do_stopwatch",
        tab: "do_screen",
        tab_label: "Do screen",
        name: "Stopwatch",
    },
    SectionDef {
        key: "tracker_appearance",
        tab: "tracker_window",
        tab_label: "Tracker window",
        name: "Appearance",
    },
    SectionDef {
        key: "focus_feed",
        tab: "integrations",
        tab_label: "Integrations",
        name: "Focus feed",
    },
];

enum OptionDef {
    Str(&'static str, &'static str),
    Num(u32, &'static str),
}

#[derive(Clone, Copy)]
enum Bounds {
    None,
    BreakDivisor,
    PauseMinutes,
    TrackerOpacity,
    FocusFeedPort,
}

impl Bounds {
    fn resolve(self) -> (Option<u32>, Option<u32>) {
        match self {
            Self::None => (None, None),
            Self::BreakDivisor => (Some(MIN_BREAK_DIVISOR), None),
            Self::PauseMinutes => (Some(MIN_PAUSE_MINUTES), None),
            Self::TrackerOpacity => (Some(0), Some(u32::from(MAX_TRACKER_OPACITY))),
            Self::FocusFeedPort => (
                Some(u32::from(MIN_FOCUS_FEED_PORT)),
                Some(u32::from(MAX_FOCUS_FEED_PORT)),
            ),
        }
    }
}

struct SettingDef {
    id: &'static str,
    label: &'static str,
    description: Option<&'static str>,
    keywords: &'static [&'static str],
    kind: SettingKind,
    section: &'static str,
    options: &'static [OptionDef],
    bounds: Bounds,
}

const COLOUR_SCHEME_OPTIONS: &[OptionDef] = &[
    OptionDef::Str("slate", "Slate"),
    OptionDef::Str("ember", "Ember"),
];

const TASK_DURATION_OPTIONS: &[OptionDef] = &[
    OptionDef::Num(0, "Not set"),
    OptionDef::Num(15, "15m"),
    OptionDef::Num(30, "30m"),
    OptionDef::Num(45, "45m"),
];

const CLOCK_STYLE_OPTIONS: &[OptionDef] = &[
    OptionDef::Str("flowtime", "Flowtime"),
    OptionDef::Str("counter", "Counter"),
];

const SETTING_DEFS: &[SettingDef] = &[
    SettingDef {
        id: "colour_scheme",
        label: "Colour scheme",
        description: Some("Application palette for all windows. Slate uses dark blue-grey surfaces and cool blue accents; Ember uses warm charcoal and gold."),
        keywords: &["theme", "colour", "color", "dark", "slate", "appearance"],
        kind: SettingKind::Select,
        section: "app_appearance",
        options: COLOUR_SCHEME_OPTIONS,
        bounds: Bounds::None,
    },
    SettingDef {
        id: "default_task_list",
        label: "Default Tasks List",
        description: Some("List new tasks are added to when no list is chosen. Leave empty to use the first writable tasks list."),
        keywords: &["task", "list", "calendar", "default", "capture"],
        kind: SettingKind::Calendar,
        section: "plan_calendar",
        options: &[],
        bounds: Bounds::None,
    },
    SettingDef {
        id: "default_event_list",
        label: "Default Events List",
        description: Some("List new events are added to when no list is chosen. Leave empty to use the first writable events list."),
        keywords: &["event", "list", "calendar", "default"],
        kind: SettingKind::Calendar,
        section: "plan_calendar",
        options: &[],
        bounds: Bounds::None,
    },
    SettingDef {
        id: "earliest_wake_up_time",
        label: "Earliest Wake Up Time",
        description: Some("Hide hours before this time on the day timeline."),
        keywords: &["wake", "morning", "timeline", "day", "start", "hours", "sleep"],
        kind: SettingKind::Time,
        section: "plan_calendar",
        options: &[],
        bounds: Bounds::None,
    },
    SettingDef {
        id: "default_task_duration",
        label: "Default Duration",
        description: None,
        keywords: &["task", "duration", "estimate", "time"],
        kind: SettingKind::Select,
        section: "plan_calendar",
        options: TASK_DURATION_OPTIONS,
        bounds: Bounds::None,
    },
    SettingDef {
        id: "clock_style",
        label: "Clock Style",
        description: None,
        keywords: &["stopwatch", "timer", "counter", "flowtime", "flomodoro"],
        kind: SettingKind::Select,
        section: "do_stopwatch",
        options: CLOCK_STYLE_OPTIONS,
        bounds: Bounds::None,
    },
    SettingDef {
        id: "flowtime_break_divisor",
        label: "Flowtime Break Divisor",
        description: Some("How much break time you earn (e.g. 5 means 1 min break for every 5 mins of work)."),
        keywords: &["flowtime", "break", "divisor", "rest"],
        kind: SettingKind::Number,
        section: "do_stopwatch",
        options: &[],
        bounds: Bounds::BreakDivisor,
    },
    SettingDef {
        id: "pause_minutes",
        label: "Pause Duration (minutes)",
        description: Some("How long pressing P pauses the timer."),
        keywords: &["pause", "timer", "hold"],
        kind: SettingKind::Number,
        section: "do_stopwatch",
        options: &[],
        bounds: Bounds::PauseMinutes,
    },
    SettingDef {
        id: "mini_tracker_enabled",
        label: "Enable Mini Tracker",
        description: Some("Show the floating stopwatch window on launch."),
        keywords: &["stopwatch", "mini tracker", "minitracker", "window", "enable", "launch"],
        kind: SettingKind::Checkbox,
        section: "do_stopwatch",
        options: &[],
        bounds: Bounds::None,
    },
    SettingDef {
        id: "tracker_opacity",
        label: "Base Opacity (%)",
        description: Some("The baseline opacity of the mini tracker window (0 to 100)."),
        keywords: &["tracker", "opacity", "transparent", "window"],
        kind: SettingKind::Number,
        section: "tracker_appearance",
        options: &[],
        bounds: Bounds::TrackerOpacity,
    },
    SettingDef {
        id: "focus_feed_enabled",
        label: "Enable Focus Feed",
        description: Some("Serve the current focus task on a local HTTP endpoint for other apps."),
        keywords: &["focus", "feed", "http", "integration", "api", "current task", "blocker"],
        kind: SettingKind::Checkbox,
        section: "focus_feed",
        options: &[],
        bounds: Bounds::None,
    },
    SettingDef {
        id: "focus_feed_port",
        label: "Focus Feed Port",
        description: Some("Loopback port for the focus feed (127.0.0.1)."),
        keywords: &["focus", "feed", "port", "http", "integration"],
        kind: SettingKind::Number,
        section: "focus_feed",
        options: &[],
        bounds: Bounds::FocusFeedPort,
    },
];

/// Build presentation metadata for every setting with defaults from [`AppSettings::default`].
#[must_use]
pub fn setting_metadata() -> Vec<SettingMeta> {
    let defaults = serde_json::to_value(AppSettings::default()).unwrap_or(Value::Null);
    SETTING_DEFS
        .iter()
        .map(|def| {
            let options = (!def.options.is_empty()).then(|| {
                def.options
                    .iter()
                    .map(|opt| match opt {
                        OptionDef::Str(value, label) => SettingOption {
                            value: json!(value),
                            label: (*label).to_string(),
                        },
                        OptionDef::Num(value, label) => SettingOption {
                            value: json!(value),
                            label: (*label).to_string(),
                        },
                    })
                    .collect()
            });
            let (min, max) = def.bounds.resolve();
            SettingMeta {
                id: def.id.to_string(),
                label: def.label.to_string(),
                description: def.description.map(ToString::to_string),
                keywords: def.keywords.iter().map(|kw| (*kw).to_string()).collect(),
                kind: def.kind,
                options,
                min,
                max,
                default_value: defaults.get(def.id).cloned(),
                section: def.section,
            }
        })
        .collect()
}

/// Assemble the settings screen's tab/section/setting schema.
#[must_use]
pub fn settings_schema() -> SettingsSchema {
    let mut tabs: Vec<SettingTab> = Vec::new();
    let metadata = setting_metadata();

    for def in SETTING_SECTIONS {
        let settings: Vec<SettingMeta> = metadata
            .iter()
            .filter(|meta| meta.section == def.key)
            .cloned()
            .collect();

        let section = SettingSection {
            name: def.name.to_string(),
            settings,
        };

        if let Some(tab) = tabs.iter_mut().find(|tab| tab.id == def.tab) {
            tab.sections.push(section);
        } else {
            tabs.push(SettingTab {
                id: def.tab.to_string(),
                label: def.tab_label.to_string(),
                sections: vec![section],
            });
        }
    }

    SettingsSchema { tabs }
}

#[cfg(test)]
mod tests;
