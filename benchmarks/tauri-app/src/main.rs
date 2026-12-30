//! Dropfold's engine behind a Tauri interface. It exists only for the framework comparison.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::process::ExitCode;
use std::sync::Arc;

use dropfold_engine::engine::{Engine, State};
use dropfold_engine::{cli, paths::Paths};
use serde_json::{Value, json};
use tauri::tray::{MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, Manager, RunEvent, WebviewUrl, WebviewWindowBuilder, WindowEvent};

type Shared<'a> = tauri::State<'a, Arc<Engine>>;

#[tauri::command]
fn snapshot(engine: Shared) -> Value {
    let state = engine.state();
    json!({
        "state": state.describe(),
        "active": matches!(state, State::Running | State::Starting),
        "paused": state == State::Paused,
        "folder": engine.watch_folder(),
        "stats": engine.activity.stats(),
        "items": engine.activity.recent(200),
        "settings": engine.settings(),
    })
}

#[tauri::command(async)]
fn save(engine: Shared, patch: Value) -> Result<(), String> {
    engine.update_settings(&patch).map_err(|e| e.to_string())
}

#[tauri::command(async)]
fn set_paused(engine: Shared, paused: bool) -> Result<(), String> {
    engine.set_paused(paused).map_err(|e| e.to_string())
}

fn open_window(app: &AppHandle) {
    #[cfg(target_os = "macos")]
    let _ = app.set_activation_policy(tauri::ActivationPolicy::Regular);
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.show();
        let _ = window.set_focus();
        return;
    }
    let window = WebviewWindowBuilder::new(app, "main", WebviewUrl::default())
        .title("Dropfold Tauri")
        .inner_size(760., 640.)
        .min_inner_size(560., 420.)
        .build();
    if let Err(e) = window {
        log::error!("Couldn't open the window: {e}");
    }
}

fn main() -> ExitCode {
    // As in Dropfold, the app starts itself again for each conversion.
    if let Some(code) = cli::run_worker() {
        return code;
    }
    let background = std::env::args().any(|a| a == "--background");
    // For the reopening test: hide a closed window with its web view, instead of removing both.
    let hide = std::env::args().any(|a| a == "--hide-on-close");
    let paths = Paths::standard();
    if let Err(e) = cli::log_to_file(&paths) {
        eprintln!("Couldn't open the log: {e}");
    }
    let Ok(program) = std::env::current_exe() else { return ExitCode::FAILURE };
    let engine = Engine::new(paths, program);

    let app = tauri::Builder::default()
        .manage(engine.clone())
        .invoke_handler(tauri::generate_handler![snapshot, save, set_paused])
        .setup(move |app| {
            #[cfg(target_os = "macos")]
            app.set_activation_policy(tauri::ActivationPolicy::Accessory);
            TrayIconBuilder::new()
                .icon(tauri::include_image!("icons/tray.png"))
                .icon_as_template(true)
                .on_tray_icon_event(|tray, event| {
                    if matches!(event, TrayIconEvent::Click { button_state: MouseButtonState::Up, .. }) {
                        open_window(tray.app_handle());
                    }
                })
                .build(app)?;
            let handle = app.handle().clone();
            engine.on_change(move || drop(handle.emit("changed", ())));
            if !background {
                open_window(app.handle());
            }
            std::thread::spawn(move || engine.start());
            Ok(())
        })
        .build(tauri::generate_context!());
    match app {
        Ok(app) => {
            app.run(move |app, event| match event {
                RunEvent::WindowEvent { label, event: WindowEvent::CloseRequested { api, .. }, .. } if hide => {
                    api.prevent_close();
                    if let Some(window) = app.get_webview_window(&label) {
                        let _ = window.hide();
                    }
                    #[cfg(target_os = "macos")]
                    let _ = app.set_activation_policy(tauri::ActivationPolicy::Accessory);
                }
                // The same signal the other two apps open their window for.
                #[cfg(target_os = "macos")]
                RunEvent::Reopen { .. } => open_window(app),
                // Closing the window leaves the tray icon, as in Dropfold.
                RunEvent::ExitRequested { api, code: None, .. } => {
                    #[cfg(target_os = "macos")]
                    let _ = app.set_activation_policy(tauri::ActivationPolicy::Accessory);
                    api.prevent_exit();
                }
                RunEvent::Exit => app.state::<Arc<Engine>>().stop(),
                _ => {}
            });
            ExitCode::SUCCESS
        }
        Err(e) => {
            log::error!("Couldn't start: {e}");
            ExitCode::FAILURE
        }
    }
}
