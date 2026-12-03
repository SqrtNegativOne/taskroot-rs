# Settings and UI state

Taskroot keeps typed application settings separate from arbitrary per-component
UI state. Both are global (not per-account) and stored as JSON in the app data
directory; see [storage and data files](architecture.md#storage-and-data-files).

## Adding a typed setting

1. Add the field and its default in `AppSettings` / `AppSettings::default()`,
   plus the matching variant and validation rule in `SettingPatch` /
   `AppSettings::apply_patch` (`src-tauri/src/settings/mod.rs`).
2. Add its presentation entry to `SETTING_DEFS` (and any new section to
   `SETTING_SECTIONS`) in `src-tauri/src/settings/metadata.rs`. Unit tests in
   `src-tauri/src/settings/metadata/tests.rs` fail `cargo nextest run` if any
   `AppSettings` field is missing from `SETTING_DEFS` or `SettingPatch`.
3. For calendar pickers, use `SettingKind::Calendar` to render a
   component-specific writable-list select (`default_task_list` /
   `default_event_list` store collection hrefs; empty means the first writable
   collection of that kind).
4. Wire any live runtime side effect (window visibility, focus feed, break
   expiry) in `src-tauri/src/ipc/settings.rs::update_setting` and add the
   corresponding case to `buildSettingPatch` in `src/routes/settings/+page.svelte`.
5. Run `cargo nextest run` in `src-tauri/` to regenerate TypeScript bindings
   under `src/lib/bindings/`.

## Persistence rules

- **`settings.json`** (`settings/persist.rs`, managed via `SettingsState` in
  `settings/storage.rs`): deserializes into `AppSettings` as a whole object.
  Missing fields fall back to `AppSettings::default()`. A malformed or wrongly
  typed file is renamed to `settings.json.bad` and replaced with defaults.
  `update_setting` accepts a typed, tagged `SettingPatch` (`{ key, value }`) and
  `AppSettings::apply_patch` rejects out-of-range or invalid values with
  `invalid-input` without writing to disk.
- **`ui-state.json`** (`get_ui_state` / `set_ui_state`): flat `{ "<key>": value }`
  map for per-component UI state (panel sizes, filters, sidebar notes, mini
  tracker position). On the frontend, access it via `persistState` in
  `src/lib/persisted.svelte.ts`.
- Do not add schema migrations, legacy key fallbacks or localStorage seeding.
