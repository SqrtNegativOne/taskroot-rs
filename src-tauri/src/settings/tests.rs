//! Settings and UI-state persistence and command-body tests.

use serde_json::{json, Value};

use super::{persist, storage, AppSettings, ClockStyle, SettingsState};

#[test]
fn settings_round_trip_and_partial_or_malformed_files_fall_back_to_defaults() {
    let dir = tempfile::tempdir().unwrap();
    let dir = dir.path();
    let settings = AppSettings {
        clock_style: ClockStyle::Counter,
        ..AppSettings::default()
    };
    persist::write_settings(dir, &settings).unwrap();

    let loaded = persist::read_settings(dir);
    assert_eq!(loaded.clock_style, ClockStyle::Counter);

    std::fs::write(persist::settings_path(dir), r#"{"pause_minutes":20}"#).unwrap();
    let partial = persist::read_settings(dir);
    assert_eq!(partial.pause_minutes, 20, "the stored field must be kept");
    assert_eq!(
        serde_json::to_value(partial).unwrap(),
        serde_json::to_value(AppSettings {
            pause_minutes: 20,
            ..AppSettings::default()
        })
        .unwrap(),
        "fields the file omits must be completed from the defaults"
    );

    std::fs::write(persist::settings_path(dir), "not json").unwrap();
    let fallback = persist::read_settings(dir);
    assert_eq!(
        serde_json::to_value(fallback).unwrap(),
        serde_json::to_value(AppSettings::default()).unwrap()
    );
    assert!(dir.join("settings.json.bad").exists());
}

#[test]
fn apply_setting_rejects_a_wrong_type_and_ignores_unknown_keys() {
    let mut settings = AppSettings::default();

    let error = persist::apply_setting(&mut settings, "pause_minutes", &json!("15"))
        .expect_err("a string must be rejected for an i32 setting");
    assert_eq!(error.code(), "invalid-input");

    assert!(!persist::apply_setting(&mut settings, "not_a_setting", &json!(1)).unwrap());
}

#[test]
fn ui_state_round_trips_and_keeps_unknown_keys() {
    let dir = tempfile::tempdir().unwrap();
    let dir = dir.path();
    let mut state = serde_json::Map::new();
    state.insert(
        "ui.date_grid.filters".to_string(),
        json!([{ "column": "status" }]),
    );

    persist::write_ui_state(dir, &state).unwrap();

    let loaded = persist::read_ui_state(dir);
    assert_eq!(
        loaded.get("ui.date_grid.filters"),
        state.get("ui.date_grid.filters")
    );
}

#[tokio::test]
async fn get_settings_returns_the_defaults_when_nothing_is_stored() {
    let dir = tempfile::tempdir().unwrap();
    let state = SettingsState::load(dir.path().to_path_buf());

    assert_eq!(
        serde_json::to_value(storage::read_settings(&state).await.unwrap()).unwrap(),
        serde_json::to_value(AppSettings::default()).unwrap()
    );
}

#[tokio::test]
async fn update_setting_round_trips_through_the_json_file() {
    let dir = tempfile::tempdir().unwrap();
    let state = SettingsState::load(dir.path().to_path_buf());

    storage::write_setting(&state, "clock_style", &json!("counter"))
        .await
        .unwrap();

    assert_eq!(
        storage::read_settings(&state).await.unwrap().clock_style,
        ClockStyle::Counter
    );
    assert_eq!(
        persist::read_settings(dir.path()).clock_style,
        ClockStyle::Counter,
        "the write must reach settings.json"
    );
}

#[tokio::test]
async fn update_setting_rejects_a_wrongly_typed_known_setting_without_writing() {
    let dir = tempfile::tempdir().unwrap();
    let state = SettingsState::load(dir.path().to_path_buf());

    let error = storage::write_setting(&state, "pause_minutes", &json!("15"))
        .await
        .unwrap_err();

    assert_eq!(error.code(), "invalid-input");
    assert!(!dir.path().join("settings.json").exists());
}

#[tokio::test]
async fn colour_scheme_defaults_to_slate() {
    let dir = tempfile::tempdir().unwrap();
    let state = SettingsState::load(dir.path().to_path_buf());
    let settings = serde_json::to_value(storage::read_settings(&state).await.unwrap()).unwrap();

    assert_eq!(settings["colour_scheme"], "slate");
}

#[tokio::test]
async fn colour_scheme_choices_survive_reopening_the_store() {
    let dir = tempfile::tempdir().unwrap();
    let state = SettingsState::load(dir.path().to_path_buf());
    let meta = AppSettings::setting_metadata()
        .into_iter()
        .find(|meta| meta.id == "colour_scheme")
        .expect("colour scheme setting must be available in Settings");

    for option in meta.options.expect("theme choices") {
        storage::write_setting(&state, "colour_scheme", &option.value)
            .await
            .unwrap();
        let reopened = SettingsState::load(dir.path().to_path_buf());
        let settings = serde_json::to_value(storage::read_settings(&reopened).await.unwrap()).unwrap();
        assert_eq!(settings["colour_scheme"], option.value);
    }
}

#[tokio::test]
async fn invalid_colour_scheme_does_not_change_saved_settings() {
    let dir = tempfile::tempdir().unwrap();
    let state = SettingsState::load(dir.path().to_path_buf());
    storage::write_setting(&state, "colour_scheme", &json!("ember"))
        .await
        .unwrap();
    let path = dir.path().join("settings.json");
    let saved = std::fs::read_to_string(&path).unwrap();

    for invalid in [json!("not-a-theme"), json!(42), Value::Null] {
        let error = storage::write_setting(&state, "colour_scheme", &invalid)
            .await
            .unwrap_err();
        assert_eq!(error.code(), "invalid-input");
        assert_eq!(std::fs::read_to_string(&path).unwrap(), saved);
        let settings = serde_json::to_value(storage::read_settings(&state).await.unwrap()).unwrap();
        assert_eq!(settings["colour_scheme"], "ember");
    }
}

#[tokio::test]
async fn ui_state_round_trips_and_is_absent_until_written() {
    let dir = tempfile::tempdir().unwrap();
    let state = SettingsState::load(dir.path().to_path_buf());
    let stored = json!({
        "operator": "and", "children": [{
            "kind": "group", "operator": "or", "children": [
                { "kind": "condition", "filter": { "column": "status", "operator": "is", "value": ["todo"] } },
                { "kind": "condition", "filter": { "column": "status", "operator": "is", "value": ["next-up"] } }
            ]
        }]
    });

    assert_eq!(
        storage::read_ui_state(&state, "ui.task_list.filters")
            .await
            .unwrap(),
        Value::Null
    );

    storage::write_ui_state(&state, "ui.task_list.filters", &stored)
        .await
        .unwrap();

    assert_eq!(
        storage::read_ui_state(&state, "ui.task_list.filters")
            .await
            .unwrap(),
        stored
    );
    assert_eq!(
        storage::all_ui_state(&state)
            .await
            .get("ui.task_list.filters"),
        Some(&stored)
    );
}

#[tokio::test]
async fn earliest_wake_up_time_defaults_to_zero_and_round_trips_through_settings_json() {
    let dir = tempfile::tempdir().unwrap();
    let state = SettingsState::load(dir.path().to_path_buf());

    assert_eq!(
        storage::read_settings(&state).await.unwrap().earliest_wake_up_time,
        0
    );

    storage::write_setting(&state, "earliest_wake_up_time", &json!(360))
        .await
        .unwrap();

    assert_eq!(
        storage::read_settings(&state).await.unwrap().earliest_wake_up_time,
        360
    );
    assert_eq!(persist::read_settings(dir.path()).earliest_wake_up_time, 360);

    let reopened = SettingsState::load(dir.path().to_path_buf());
    assert_eq!(
        storage::read_settings(&reopened)
            .await
            .unwrap()
            .earliest_wake_up_time,
        360
    );
}

#[tokio::test]
async fn failed_writes_leave_in_memory_settings_and_ui_state_unchanged() {
    let dir = tempfile::tempdir().unwrap();
    let state = SettingsState::load(dir.path().to_path_buf());

    storage::write_setting(&state, "clock_style", &json!("counter"))
        .await
        .unwrap();
    storage::write_ui_state(&state, "view", &json!("week"))
        .await
        .unwrap();

    // Replace both JSON files with directories so atomic replacement fails.
    std::fs::remove_file(dir.path().join("settings.json")).unwrap();
    std::fs::create_dir(dir.path().join("settings.json")).unwrap();
    std::fs::remove_file(dir.path().join("ui-state.json")).unwrap();
    std::fs::create_dir(dir.path().join("ui-state.json")).unwrap();

    let settings_err = storage::write_setting(&state, "clock_style", &json!("flowtime"))
        .await
        .unwrap_err();
    assert_eq!(settings_err.code(), "store");
    assert_eq!(
        storage::read_settings(&state).await.unwrap().clock_style,
        ClockStyle::Counter,
        "in-memory settings must not diverge when persistence fails"
    );

    let ui_err = storage::write_ui_state(&state, "view", &json!("month"))
        .await
        .unwrap_err();
    assert_eq!(ui_err.code(), "store");
    assert_eq!(
        storage::read_ui_state(&state, "view").await.unwrap(),
        json!("week"),
        "in-memory ui-state must not diverge when persistence fails"
    );
}

#[tokio::test]
async fn invalid_clock_style_does_not_change_saved_settings() {
    let dir = tempfile::tempdir().unwrap();
    let state = SettingsState::load(dir.path().to_path_buf());
    storage::write_setting(&state, "clock_style", &json!("counter"))
        .await
        .unwrap();
    let path = dir.path().join("settings.json");
    let saved = std::fs::read_to_string(&path).unwrap();

    for invalid in [json!("pomodoro"), json!(42), Value::Null] {
        let error = storage::write_setting(&state, "clock_style", &invalid)
            .await
            .unwrap_err();
        assert_eq!(error.code(), "invalid-input");
        assert_eq!(std::fs::read_to_string(&path).unwrap(), saved);
        assert_eq!(
            storage::read_settings(&state).await.unwrap().clock_style,
            ClockStyle::Counter
        );
    }
}

#[test]
fn settings_file_with_removed_keys_loads_valid_fields_without_error() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        persist::settings_path(dir.path()),
        r#"{
            "default_calendar_view": "week",
            "day_timeline_start_view": 420,
            "keybinding_launcher": "Meta+Space",
            "keybinding_open_settings": "Ctrl+,",
            "keybinding_restore_app": "Ctrl+Alt+R",
            "tracker_show_border": false,
            "clock_style": "counter",
            "pause_minutes": 15
        }"#,
    )
    .unwrap();

    let loaded = persist::read_settings(dir.path());
    assert_eq!(loaded.clock_style, ClockStyle::Counter);
    assert_eq!(loaded.pause_minutes, 15);
    assert!(!dir.path().join("settings.json.bad").exists());
}
