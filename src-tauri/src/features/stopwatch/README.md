# Stopwatch feature

Pure clock/focus state machine plus persistence and optional localhost HTTP feed.
Never imports `ipc` or `bootstrap`; `bootstrap` constructs `StopwatchManager`
and `ipc/stopwatch.rs` mutates it and emits `stopwatch-updated`.

- `state.rs` — Tauri-free tagged phase machine (`paused`, `running`, `breaking`,
  `stopped`), `StopwatchManager` mutex wrapper and epoch-millis helpers. Work
  counts up; breaks count down 1/5 of work (1/4 past the long-break threshold).
  Finished breaks enter `stopped` and the next start begins a fresh session.
- `history.rs` — append-only log of completed work/break segments in
  `stopwatch-history.json` (malformed files rename to `.bad`).
- `focus.rs` — persists tracked task id, label and source in
  `stopwatch-focus.json` (survives restarts; independent of VTODO status).
- `credits.rs` — Tauri-free work-time aggregation, `CalDAV` `time_spent`
  crediting, pre-account-switch focus flushing and live `task_title` hydration.
- `feed.rs` — opt-in loopback HTTP/SSE feed; see
  [focus feed](../../../../docs/focus-feed.md).
- `tauri.rs` — resolves managed `StopwatchManager` and schedules the single
  cancellable Rust flowtime break-expiry timer (`BreakExpiryTimer`).

Frontends project elapsed/remaining time from Rust timestamps. In flowtime mode,
Rust's `BreakExpiryTimer` completes breaks automatically at zero and emits
`StopwatchUpdated`, which dims the mini tracker and triggers main-window
break-over audio in `feedback.ts` (without an overlay). `StopwatchState` carries
the resolved live `task_title` directly so neither the Do screen nor the mini
tracker needs an unfiltered `query_tasks` fetch to display the focused task.
