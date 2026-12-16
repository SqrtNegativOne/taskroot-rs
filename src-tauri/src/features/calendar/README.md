# Calendar feature

The CalDAV-backed task and event domain. Base feature: imports no other feature,
`bootstrap`, `ipc`, `platform` or Tauri (its Tauri adapter lives in
`ipc/session.rs`). Outside code should prefer `mod.rs` re-exports.

## Modules

- `domain/` — DTOs, typed IDs, recursive AND/OR `FilterGroup<F>`, recurrence and
  `EventTiming` / `TaskTiming` render normalization.
- `caldav/` — HTTP transport, XML parsers, discovery, multi-profile accounts,
  session leases and collection lifecycle (`account/`).
- `ics/` — `ical-rs` CST-backed lossless `.ics` reader/writer; see
  [CalDAV](../../../../docs/caldav.md) and
  [iCalendar mapping](../../../../docs/icalendar-mapping.md).
- `store/` — in-memory resource map with `id -> href` lookup indexes
  (`model.rs`), `RwLock` + serialized `write_lock` `StoreState` (`state.rs`),
  recursive query engine (`query/`) and read-modify-write ops (`ops/`).
- `history/` — session-scoped raw-ICS Undo/Redo stack (`UndoHistory`,
  `UndoState`, `UndoOutcome`, `undo`, `redo`).
- `session.rs` — the headless `Session` used by the CLI.
- `occurrences.rs` & `event_query.rs` — recurrence expansion into
  `EventInstance`, and filtered projection that expands matching rows while
  retaining every master/exception as suppression and rule context.
- `window.rs` & `task_dates.rs` — shared `RenderWindow` and task start/due date
  marker projection.

## Projection and filter semantics

- `domain/event_timing.rs` and `domain/task_timing.rs` normalize stored date
  strings for rendering: all-day stays floating; timed resolves in the item's
  zone (or the host's local timezone when floating).
- `event_query.rs` filters and sorts raw rows, then expands only matching rows
  while keeping all masters/exceptions for cancellation suppression and rule
  inheritance.
- Filters are `FilterGroup<F> { operator, children }` trees with independent
  AND/OR per group:
  - `query/matcher.rs` owns traversal, ignores unfinished leaves and empty
    groups (including inside OR), treats an ineffective root as match-all, ANDs
    text search with the tree, and evaluates multi-value leaves as ANY inclusion
    / NONE exclusion.
  - `is empty` and `is not empty` are effective without a value (stored values
    are ignored). Absence, blank text, empty tag lists, absent priority and
    `TaskPriority::None` all count as empty. Presence and value comparisons live
    in `query/columns.rs`.

## Loading and writes

- `AccountService::refresh_with_progress` fetches collections concurrently
  outside the store lock (applying progressively on cold startup and atomically
  under `Store::revision()` on warm refresh); every resource and collection
  mutation bumps the revision. Startup retries transient `Remote` failures up
  to 20 times with exponential backoff (200 ms → 2 s cap); Refresh does not
  retry.
- `store/ops/` owns serialized writes (`StoreState::lock_writes()`), conditional
  writes, writability preflight, compound operations (`rename_tag`,
  `convert_event_to_task`) and scoped recurring mutations. Every CalDAV write
  runs without holding the `StoreState` read-write lock so read queries stay
  unblocked while network I/O runs. See
  [CalDAV](../../../../docs/caldav.md),
  [known limitations](../../../../docs/known-limitations.md) and
  [settings](../../../../docs/settings.md).
