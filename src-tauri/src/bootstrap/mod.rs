//! Composition root: build the app, register commands and start runtimes.

use tauri::Manager;
use tauri_plugin_global_shortcut::GlobalShortcutExt;
use tauri_specta::Event;

use crate::features::{calendar, reminders, stopwatch};
use crate::ipc;
use crate::ipc_events::StopwatchUpdated;
use crate::platform;
use crate::settings::SettingsState;

pub const LAUNCHER_SHORTCUT: &str = "CommandOrControl+Shift+Space";

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    if let Err(error) = try_run() {
        eprintln!("error while running tauri application: {error}");
    }
}

// `generate_context!` expands to Tauri's own config loader, which terminates the
// process on a malformed manifest. The stack frame belongs to that macro, not to
// a function we can split.
#[allow(clippy::exit, clippy::large_stack_frames)]
fn app_context() -> tauri::Context {
    tauri::generate_context!()
}

fn try_run() -> tauri::Result<()> {
    let context = app_context();
    platform::configure_dev_webview_storage(&context);
    platform::configure_webview_flags();
    build_app().run(context)
}

fn build_app() -> tauri::Builder<tauri::Wry> {
    let specta = ipc::specta_builder();
    let invoke_handler = specta.invoke_handler();

    tauri::Builder::default()
        .plugin(
            tauri_plugin_global_shortcut::Builder::new()
                .with_handler(|app, _shortcut, event| {
                    if event.state() == tauri_plugin_global_shortcut::ShortcutState::Pressed {
                        toggle_launcher_from_shortcut(app);
                    }
                })
                .build(),
        )
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            platform::restore_main(app);
        }))
        .setup(move |app| {
            specta.mount_events(app);
            setup_app(app)
        })
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_notification::init())
        .on_window_event(platform::handle_window_event)
        .invoke_handler(invoke_handler)
}

fn toggle_launcher_from_shortcut(app: &tauri::AppHandle) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        if let Err(error) = platform::toggle_launcher_window(&app).await {
            eprintln!("Failed to toggle launcher: {error}");
        }
    });
}

fn setup_app(app: &mut tauri::App) -> Result<(), Box<dyn std::error::Error>> {
    let _ = app.global_shortcut().register(LAUNCHER_SHORTCUT);
    app.manage(reminders::ReminderState::default());
    let http = calendar::HttpClient::new()?;
    let handle = app.handle().clone();

    platform::build_tray(app, |app| {
        let app = app.clone();
        tauri::async_runtime::spawn(async move {
            ipc::stopwatch::flush_and_credit_on_exit(&app).await;
            platform::quit_app(&app);
        });
    })?;

    let data_dir = platform::app_data_dir(&handle)?;
    crate::perf::init(data_dir.join("perf.log"));
    let stopwatch_manager = stopwatch::StopwatchManager::load(&data_dir);
    let initial_stopwatch = stopwatch_manager.snapshot().ok();
    app.manage(stopwatch_manager);
    app.manage(stopwatch::BreakExpiryTimer::new(std::sync::Arc::new(
        |app, state| {
            let _ = StopwatchUpdated(state).emit(app);
        },
    )));
    handle.manage(calendar::account::AccountService::new(
        std::sync::Arc::new(calendar::account::JsonAccountRepository::new(
            data_dir.clone(),
        )),
        std::sync::Arc::new(calendar::account::KeychainCredentials),
        http,
    ));
    let mut settings_state = SettingsState::load(data_dir);
    let initial = settings_state.current_settings();
    let clock_style = initial.clock_style;
    let focus_feed_enabled = initial.focus_feed_enabled;
    let focus_feed_port = initial.focus_feed_port;
    let minitracker_enabled = initial.mini_tracker_enabled;
    platform::start_minitracker_topmost_guard(&handle);
    handle.manage(settings_state);
    handle.manage(calendar::StoreState::new(calendar::Store::new()));
    handle.manage(stopwatch::FocusFeedController::new(handle.clone()));
    if let Some(snapshot) = initial_stopwatch.as_ref() {
        stopwatch::sync_break_expiry(&handle, snapshot, clock_style);
    }
    let mini_handle = handle.clone();
    tauri::async_runtime::spawn(async move {
        if let Err(error) =
            platform::set_minitracker_visible(&mini_handle, minitracker_enabled).await
        {
            eprintln!("Failed to initialize mini tracker: {error}");
        }
    });
    ipc::session::start_load(handle.clone());
    if focus_feed_enabled {
        let feed_handle = handle.clone();
        tauri::async_runtime::spawn(async move {
            if let Some(feed) = feed_handle.try_state::<stopwatch::FocusFeedController>() {
                if let Err(error) = feed.reconfigure(true, focus_feed_port).await {
                    eprintln!("Focus feed failed to start: {error}");
                }
            }
        });
    }
    reminders::start_reminder_engine(handle);

    Ok(())
}
