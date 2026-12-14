use tauri::{AppHandle, Emitter, Manager};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, ShortcutState};
use voxbuffer_core::{ActionFeedback, ActionKind, EngineStateKind, HotkeyAction};

use crate::tray::refresh_tray_labels;
use crate::AppState;

pub fn sync_global_shortcuts(app: &AppHandle, state: &AppState) -> Result<(), String> {
    let gs = app.global_shortcut();
    let _ = gs.unregister_all();

    if *state.hotkeys_suspended.lock().unwrap() {
        return Ok(());
    }

    let hotkeys = state.settings.lock().unwrap().hotkeys.clone();
    for action in HotkeyAction::all() {
        let Some(accel) = hotkeys.get(&action) else {
            continue;
        };
        gs.on_shortcut(accel.as_str(), move |app_handle, _shortcut, event| {
            if event.state == ShortcutState::Pressed {
                execute_hotkey_action(app_handle, action);
            }
        })
        .map_err(|e| format!("Falha ao registrar atalho '{}': {}", accel, e))?;
    }

    Ok(())
}

pub fn execute_hotkey_action(app: &AppHandle, action: HotkeyAction) {
    let state = app.state::<std::sync::Arc<AppState>>();

    match action {
        HotkeyAction::SaveBuffer => match state.engine.save_buffer_only() {
            Ok(session) => {
                let _ = app.emit("voxbuffer://sessions-changed", ());
                let _ = app.emit(
                    "voxbuffer://action-feedback",
                    ActionFeedback {
                        kind: ActionKind::BufferSaved,
                        message: format!("Highlight salvo: {}", session.title),
                        session_id: Some(session.id),
                    },
                );
            }
            Err(err) => {
                let _ = app.emit(
                    "voxbuffer://action-feedback",
                    ActionFeedback {
                        kind: ActionKind::Error,
                        message: err.to_string(),
                        session_id: None,
                    },
                );
            }
        },
        HotkeyAction::ToggleContinuousRecording => {
            let current = state.engine.snapshot().state;
            if current == EngineStateKind::ContinuousRecording {
                match state.engine.stop_continuous() {
                    Ok(session) => {
                        refresh_tray_labels(app, EngineStateKind::Buffering);
                        let _ = app.emit("voxbuffer://sessions-changed", ());
                        let _ = app.emit(
                            "voxbuffer://action-feedback",
                            ActionFeedback {
                                kind: ActionKind::ContinuousStopped,
                                message: format!("Gravação finalizada: {}", session.title),
                                session_id: Some(session.id),
                            },
                        );
                    }
                    Err(err) => {
                        let _ = app.emit(
                            "voxbuffer://action-feedback",
                            ActionFeedback {
                                kind: ActionKind::Error,
                                message: err.to_string(),
                                session_id: None,
                            },
                        );
                    }
                }
            } else {
                match state.engine.start_continuous_from_buffer() {
                    Ok(session) => {
                        refresh_tray_labels(app, EngineStateKind::ContinuousRecording);
                        let _ = app.emit("voxbuffer://sessions-changed", ());
                        let _ = app.emit(
                            "voxbuffer://action-feedback",
                            ActionFeedback {
                                kind: ActionKind::ContinuousStarted,
                                message: "Buffer salvo — gravação contínua iniciada".to_string(),
                                session_id: Some(session.id),
                            },
                        );
                    }
                    Err(err) => {
                        let _ = app.emit(
                            "voxbuffer://action-feedback",
                            ActionFeedback {
                                kind: ActionKind::Error,
                                message: err.to_string(),
                                session_id: None,
                            },
                        );
                    }
                }
            }
        }
        HotkeyAction::QuickNote => {
            if let Some(win) = app.get_webview_window("main") {
                let _ = win.unminimize();
                let _ = win.show();
                let _ = win.set_focus();
            }
            let anchor = state.engine.capture_live_anchor();
            let _ = app.emit("voxbuffer://focus-note", &anchor);
        }
        HotkeyAction::TogglePauseBuffer => match state.engine.toggle_pause() {
            Ok(new_state) => {
                refresh_tray_labels(app, new_state);
                let (kind, msg) = if new_state == EngineStateKind::Paused {
                    (ActionKind::MicPaused, "Buffer em pausa".to_string())
                } else {
                    (ActionKind::MicResumed, "Buffer retomado".to_string())
                };
                let _ = app.emit(
                    "voxbuffer://action-feedback",
                    ActionFeedback {
                        kind,
                        message: msg,
                        session_id: None,
                    },
                );
            }
            Err(err) => {
                let _ = app.emit(
                    "voxbuffer://action-feedback",
                    ActionFeedback {
                        kind: ActionKind::Error,
                        message: err.to_string(),
                        session_id: None,
                    },
                );
            }
        },
    }
}
