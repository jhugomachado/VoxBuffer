mod audio_capture;
mod commands;
mod hotkeys_bridge;
mod popup;
mod protocol;
mod tray;

use std::fs;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use directories::{ProjectDirs, UserDirs};
use tauri::{Manager, WindowEvent};
use voxbuffer_core::{AppSettings, RecorderEngine};

use crate::audio_capture::AudioCaptureManager;
use crate::hotkeys_bridge::sync_global_shortcuts;
use crate::popup::HighlightPopupPayload;
use crate::protocol::handle_voxaudio_request;
use crate::tray::setup_tray;

pub struct AppState {
    pub settings: Mutex<AppSettings>,
    pub config_path: PathBuf,
    pub engine: RecorderEngine,
    pub audio: AudioCaptureManager,
    pub hotkeys_suspended: Mutex<bool>,
    pub last_highlight_popup: Mutex<Option<HighlightPopupPayload>>,
}

fn resolve_paths() -> (PathBuf, PathBuf) {
    let config_dir = ProjectDirs::from("app", "voxbuffer", "VoxBuffer")
        .map(|d| d.config_dir().to_path_buf())
        .unwrap_or_else(|| PathBuf::from(".voxbuffer"));

    let default_output_dir = UserDirs::new()
        .and_then(|u| u.audio_dir().map(|p| p.join("VoxBuffer")))
        .or_else(|| UserDirs::new().and_then(|u| u.document_dir().map(|p| p.join("VoxBuffer"))))
        .unwrap_or_else(|| config_dir.join("recordings"));

    (config_dir.join("settings.json"), default_output_dir)
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let (config_path, default_output_dir) = resolve_paths();
    let settings = AppSettings::load_or_create(&config_path, &default_output_dir)
        .unwrap_or_else(|_| AppSettings::with_default_output_dir(default_output_dir.clone()));

    let _ = fs::create_dir_all(&settings.output_dir);
    let engine = RecorderEngine::new(&settings, 48_000);

    let builder = tauri::Builder::default()
        .plugin(tauri_plugin_autostart::init(
            tauri_plugin_autostart::MacosLauncher::LaunchAgent,
            Some(vec!["--minimized"]),
        ))
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(tauri_plugin_process::init())
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init());

    let engine_for_setup = engine.clone();
    let settings_for_setup = settings.clone();
    let config_path_for_setup = config_path.clone();

    builder
        .setup(move |app| {
            use tauri_plugin_autostart::ManagerExt;
            let autolaunch = app.autolaunch();
            if settings_for_setup.auto_start {
                let _ = autolaunch.enable();
            } else {
                let _ = autolaunch.disable();
            }

            if settings_for_setup.minimize_to_tray
                && std::env::args().any(|arg| arg == "--minimized")
            {
                if let Some(win) = app.get_webview_window("main") {
                    let _ = win.hide();
                }
            }

            let audio = AudioCaptureManager::start(
                app.handle().clone(),
                engine_for_setup.clone(),
                &settings_for_setup,
            );

            let state = Arc::new(AppState {
                settings: Mutex::new(settings_for_setup),
                config_path: config_path_for_setup,
                engine: engine_for_setup,
                audio,
                hotkeys_suspended: Mutex::new(false),
                last_highlight_popup: Mutex::new(None),
            });

            app.manage(state.clone());
            setup_tray(app.handle())?;

            if let Err(err) = sync_global_shortcuts(app.handle(), &state) {
                eprintln!("[voxbuffer] Aviso ao registrar atalhos globais: {}", err);
            }

            Ok(())
        })
        .register_uri_scheme_protocol("voxaudio", |ctx, request| {
            let state = ctx.app_handle().state::<Arc<AppState>>();
            handle_voxaudio_request(state.inner(), request)
        })
        .on_window_event(|window, event| {
            if let WindowEvent::CloseRequested { api, .. } = event {
                if window.label() == "main" {
                    let state = window.app_handle().state::<Arc<AppState>>();
                    // Always turn off mic monitoring when hiding/closing
                    let _ = state.audio.set_monitoring(false);
                    let minimize = state.settings.lock().unwrap().minimize_to_tray;
                    if minimize {
                        api.prevent_close();
                        let _ = window.hide();
                    }
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            commands::get_initial_state,
            commands::list_audio_devices_cmd,
            commands::list_sessions_cmd,
            commands::get_session_cmd,
            commands::get_engine_snapshot_cmd,
            commands::save_buffer_only_cmd,
            commands::start_continuous_cmd,
            commands::stop_continuous_cmd,
            commands::toggle_pause_cmd,
            commands::capture_live_anchor_cmd,
            commands::rename_active_session_cmd,
            commands::add_live_note_cmd,
            commands::update_live_note_cmd,
            commands::delete_live_note_cmd,
            commands::add_session_note_cmd,
            commands::update_session_note_cmd,
            commands::delete_session_note_cmd,
            commands::rename_session_cmd,
            commands::delete_session_cmd,
            commands::export_session_markdown_cmd,
            commands::update_settings_cmd,
            commands::suspend_hotkeys_cmd,
            commands::set_key_tester_active_cmd,
            commands::set_mic_monitoring_cmd,
            commands::get_last_highlight_popup_cmd,
            commands::reveal_file_in_explorer_cmd,
            commands::open_session_folder_cmd,
        ])
        .run(tauri::generate_context!())
        .expect("error while running VoxBuffer");
}
