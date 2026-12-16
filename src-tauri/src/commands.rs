use std::fs;
use std::sync::Arc;

use serde::Serialize;
use tauri::{AppHandle, Emitter, State};
use voxbuffer_core::engine::LiveAnchor;
use voxbuffer_core::{
    delete_session, export_notes_markdown, list_sessions, load_session, save_session_metadata,
    AppSettings, EngineSnapshot, EngineStateKind, RecordingSession, TimestampedNote,
};

use crate::audio_capture::{list_input_devices, AudioDeviceInfo};
use crate::hotkeys_bridge::{set_key_tester_active, sync_global_shortcuts};
use crate::popup::{reveal_file_in_explorer, show_highlight_popup, HighlightPopupPayload};
use crate::tray::refresh_tray_labels;
use crate::AppState;

#[derive(Debug, Clone, Serialize)]
pub struct InitialAppState {
    pub settings: AppSettings,
    pub snapshot: EngineSnapshot,
    pub sessions: Vec<RecordingSession>,
    pub devices: Vec<AudioDeviceInfo>,
    pub mic_error: Option<String>,
    pub active_device_name: Option<String>,
    pub mic_monitoring: bool,
}

#[tauri::command]
pub fn get_initial_state(state: State<'_, Arc<AppState>>) -> Result<InitialAppState, String> {
    let settings = state.settings.lock().unwrap().clone();
    let snapshot = state.engine.snapshot();
    let sessions = list_sessions(&settings.output_dir).map_err(|e| e.to_string())?;
    let devices = list_input_devices();
    let (mic_error, active_device_name) = state.audio.status.current();
    let mic_monitoring = state.audio.is_monitoring();

    Ok(InitialAppState {
        settings,
        snapshot,
        sessions,
        devices,
        mic_error,
        active_device_name,
        mic_monitoring,
    })
}

#[tauri::command]
pub fn list_audio_devices_cmd() -> Vec<AudioDeviceInfo> {
    list_input_devices()
}

#[tauri::command]
pub fn list_sessions_cmd(state: State<'_, Arc<AppState>>) -> Result<Vec<RecordingSession>, String> {
    let output_dir = state.settings.lock().unwrap().output_dir.clone();
    list_sessions(&output_dir).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn get_session_cmd(
    session_id: String,
    state: State<'_, Arc<AppState>>,
) -> Result<RecordingSession, String> {
    let output_dir = state.settings.lock().unwrap().output_dir.clone();
    load_session(&output_dir, &session_id).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn get_engine_snapshot_cmd(state: State<'_, Arc<AppState>>) -> EngineSnapshot {
    state.engine.snapshot()
}

#[tauri::command]
pub async fn save_buffer_only_cmd(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
) -> Result<RecordingSession, String> {
    let engine = state.engine.clone();
    let session = tauri::async_runtime::spawn_blocking(move || engine.save_buffer_only())
        .await
        .map_err(|e| format!("Falha interna ao salvar highlight: {}", e))?
        .map_err(|e| e.to_string())?;

    if let Some(ref path) = session.saved_path {
        show_highlight_popup(
            &app,
            session.audio_file.clone(),
            path.clone(),
            session.duration_sec,
        );
    }
    let _ = app.emit("voxbuffer://sessions-changed", ());
    Ok(session)
}

#[tauri::command]
pub async fn start_continuous_cmd(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
) -> Result<RecordingSession, String> {
    let engine = state.engine.clone();
    let session =
        tauri::async_runtime::spawn_blocking(move || engine.start_continuous_from_buffer())
            .await
            .map_err(|e| format!("Falha interna ao iniciar reunião: {}", e))?
            .map_err(|e| e.to_string())?;

    refresh_tray_labels(&app, EngineStateKind::ContinuousRecording);
    let _ = app.emit("voxbuffer://sessions-changed", ());
    Ok(session)
}

#[tauri::command]
pub async fn stop_continuous_cmd(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
) -> Result<RecordingSession, String> {
    let engine = state.engine.clone();
    let session = tauri::async_runtime::spawn_blocking(move || engine.stop_continuous())
        .await
        .map_err(|e| format!("Falha interna ao encerrar reunião: {}", e))?
        .map_err(|e| e.to_string())?;

    refresh_tray_labels(&app, EngineStateKind::Buffering);
    let _ = app.emit("voxbuffer://sessions-changed", ());
    Ok(session)
}

#[tauri::command]
pub fn toggle_pause_cmd(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
) -> Result<EngineStateKind, String> {
    let new_state = state.engine.toggle_pause().map_err(|e| e.to_string())?;
    refresh_tray_labels(&app, new_state);
    Ok(new_state)
}

#[tauri::command]
pub fn capture_live_anchor_cmd(state: State<'_, Arc<AppState>>) -> LiveAnchor {
    state.engine.capture_live_anchor()
}

#[tauri::command]
pub fn rename_active_session_cmd(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    title: String,
) -> Result<EngineSnapshot, String> {
    let snap = state
        .engine
        .rename_active_session(title)
        .map_err(|e| e.to_string())?;
    let _ = app.emit("voxbuffer://sessions-changed", ());
    Ok(snap)
}

#[tauri::command]
pub fn add_live_note_cmd(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    text: String,
    anchor_sample: Option<u64>,
    target_elapsed_sec: Option<f64>,
) -> Result<EngineSnapshot, String> {
    let snap = state
        .engine
        .add_live_note(text, anchor_sample, target_elapsed_sec)
        .map_err(|e| e.to_string())?;
    if snap.state == EngineStateKind::ContinuousRecording {
        let _ = app.emit("voxbuffer://sessions-changed", ());
    }
    Ok(snap)
}

#[tauri::command]
pub fn update_live_note_cmd(
    state: State<'_, Arc<AppState>>,
    note_id: String,
    text: String,
) -> Result<EngineSnapshot, String> {
    state
        .engine
        .update_live_note(&note_id, text)
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn delete_live_note_cmd(
    state: State<'_, Arc<AppState>>,
    note_id: String,
) -> Result<EngineSnapshot, String> {
    state
        .engine
        .delete_live_note(&note_id)
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn add_session_note_cmd(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    session_id: String,
    timestamp_sec: f64,
    text: String,
) -> Result<RecordingSession, String> {
    let clean = text.trim().to_string();
    if clean.is_empty() {
        return Err("Texto da anotação não pode estar vazio".to_string());
    }
    let output_dir = state.settings.lock().unwrap().output_dir.clone();
    let mut session = load_session(&output_dir, &session_id).map_err(|e| e.to_string())?;
    let now = chrono::Utc::now().to_rfc3339();
    let clamped_ts =
        ((timestamp_sec.clamp(0.0, session.duration_sec.max(0.0))) * 100.0).round() / 100.0;
    session.notes.push(TimestampedNote {
        id: uuid::Uuid::new_v4().to_string(),
        timestamp_sec: clamped_ts,
        text: clean,
        created_at: now.clone(),
        updated_at: now,
        is_marker: false,
    });
    session.notes.sort_by(|a, b| {
        a.timestamp_sec
            .partial_cmp(&b.timestamp_sec)
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    save_session_metadata(&output_dir, &session).map_err(|e| e.to_string())?;
    let _ = app.emit("voxbuffer://sessions-changed", ());
    Ok(session)
}

#[tauri::command]
pub fn update_session_note_cmd(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    session_id: String,
    note_id: String,
    text: String,
    timestamp_sec: Option<f64>,
) -> Result<RecordingSession, String> {
    let output_dir = state.settings.lock().unwrap().output_dir.clone();
    let mut session = load_session(&output_dir, &session_id).map_err(|e| e.to_string())?;
    let max_dur = session.duration_sec.max(0.0);
    let note = session
        .notes
        .iter_mut()
        .find(|n| n.id == note_id)
        .ok_or_else(|| "Anotação não encontrada".to_string())?;
    note.text = text.trim().to_string();
    if let Some(ts) = timestamp_sec {
        note.timestamp_sec = (ts.clamp(0.0, max_dur) * 100.0).round() / 100.0;
    }
    note.updated_at = chrono::Utc::now().to_rfc3339();
    session.notes.sort_by(|a, b| {
        a.timestamp_sec
            .partial_cmp(&b.timestamp_sec)
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    save_session_metadata(&output_dir, &session).map_err(|e| e.to_string())?;
    let _ = app.emit("voxbuffer://sessions-changed", ());
    Ok(session)
}

#[tauri::command]
pub fn delete_session_note_cmd(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    session_id: String,
    note_id: String,
) -> Result<RecordingSession, String> {
    let output_dir = state.settings.lock().unwrap().output_dir.clone();
    let mut session = load_session(&output_dir, &session_id).map_err(|e| e.to_string())?;
    session.notes.retain(|n| n.id != note_id);
    save_session_metadata(&output_dir, &session).map_err(|e| e.to_string())?;
    let _ = app.emit("voxbuffer://sessions-changed", ());
    Ok(session)
}

#[tauri::command]
pub fn rename_session_cmd(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    session_id: String,
    title: String,
) -> Result<RecordingSession, String> {
    let clean = title.trim().to_string();
    if clean.is_empty() {
        return Err("Título inválido".to_string());
    }
    let output_dir = state.settings.lock().unwrap().output_dir.clone();
    let mut session = load_session(&output_dir, &session_id).map_err(|e| e.to_string())?;
    session.title = clean;
    save_session_metadata(&output_dir, &session).map_err(|e| e.to_string())?;
    let _ = app.emit("voxbuffer://sessions-changed", ());
    Ok(session)
}

#[tauri::command]
pub fn delete_session_cmd(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    session_id: String,
) -> Result<(), String> {
    let snap = state.engine.snapshot();
    if snap.active_session.as_ref().map(|s| s.id.as_str()) == Some(session_id.as_str()) {
        return Err("Não é possível excluir a reunião em andamento".to_string());
    }
    let output_dir = state.settings.lock().unwrap().output_dir.clone();
    delete_session(&output_dir, &session_id).map_err(|e| e.to_string())?;
    let _ = app.emit("voxbuffer://sessions-changed", ());
    Ok(())
}

#[tauri::command]
pub fn export_session_markdown_cmd(
    state: State<'_, Arc<AppState>>,
    session_id: String,
    destination_path: Option<String>,
) -> Result<String, String> {
    let output_dir = state.settings.lock().unwrap().output_dir.clone();
    let session = load_session(&output_dir, &session_id).map_err(|e| e.to_string())?;
    let md = export_notes_markdown(&session);
    if let Some(dest) = destination_path {
        fs::write(&dest, md.as_bytes()).map_err(|e| e.to_string())?;
    }
    Ok(md)
}

#[tauri::command]
pub fn update_settings_cmd(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    mut new_settings: AppSettings,
) -> Result<AppSettings, String> {
    new_settings.validate().map_err(|e| e.to_string())?;

    let prev = state.settings.lock().unwrap().clone();
    let device_changed = new_settings.selected_device_id != prev.selected_device_id;
    let hotkeys_changed = new_settings.hotkeys != prev.hotkeys;

    if device_changed && state.engine.snapshot().state == EngineStateKind::ContinuousRecording {
        return Err("Encerre a reunião antes de trocar o microfone.".to_string());
    }

    fs::create_dir_all(&new_settings.output_dir).map_err(|e| e.to_string())?;
    new_settings
        .save(&state.config_path)
        .map_err(|e| e.to_string())?;

    *state.settings.lock().unwrap() = new_settings.clone();
    state.engine.apply_settings(&new_settings);
    state.audio.dsp_atomics.update_from_settings(&new_settings);

    if device_changed {
        state
            .audio
            .select_device(new_settings.selected_device_id.clone());
    }

    if hotkeys_changed {
        if let Err(err) = sync_global_shortcuts(&app, &state) {
            let mut rolled_back = new_settings.clone();
            rolled_back.hotkeys = prev.hotkeys.clone();
            let _ = rolled_back.save(&state.config_path);
            *state.settings.lock().unwrap() = rolled_back;
            let _ = sync_global_shortcuts(&app, &state);
            return Err(err);
        }
    }

    if new_settings.auto_start != prev.auto_start {
        use tauri_plugin_autostart::ManagerExt;
        let autolaunch = app.autolaunch();
        if new_settings.auto_start {
            let _ = autolaunch.enable();
        } else {
            let _ = autolaunch.disable();
        }
    }

    let _ = app.emit("voxbuffer://settings-changed", &new_settings);
    Ok(new_settings)
}

#[tauri::command]
pub fn suspend_hotkeys_cmd(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    suspended: bool,
) -> Result<(), String> {
    *state.hotkeys_suspended.lock().unwrap() = suspended;
    sync_global_shortcuts(&app, &state)
}

#[tauri::command]
pub fn set_key_tester_active_cmd(app: AppHandle, active: bool) {
    set_key_tester_active(&app, active);
}

#[tauri::command]
pub async fn set_mic_monitoring_cmd(
    state: State<'_, Arc<AppState>>,
    enabled: bool,
) -> Result<bool, String> {
    let audio = state.audio.clone();
    tauri::async_runtime::spawn_blocking(move || audio.set_monitoring(enabled))
        .await
        .map_err(|e| format!("Erro ao alterar retorno do microfone: {}", e))?
}

#[tauri::command]
pub fn get_last_highlight_popup_cmd(
    state: State<'_, Arc<AppState>>,
) -> Option<HighlightPopupPayload> {
    state.last_highlight_popup.lock().unwrap().clone()
}

#[tauri::command]
pub fn reveal_file_in_explorer_cmd(app: AppHandle, file_path: String) -> Result<(), String> {
    reveal_file_in_explorer(&app, &file_path)
}

#[tauri::command]
pub fn open_session_folder_cmd(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    session_id: Option<String>,
) -> Result<(), String> {
    let output_dir = state.settings.lock().unwrap().output_dir.clone();
    if let Some(id) = session_id {
        if let Ok(session) = load_session(&output_dir, &id) {
            if let Some(ref saved_path) = session.saved_path {
                return reveal_file_in_explorer(&app, saved_path);
            }
        }
        let target =
            voxbuffer_core::session::session_dir(&output_dir, &id).map_err(|e| e.to_string())?;
        fs::create_dir_all(&target).map_err(|e| e.to_string())?;
        return crate::popup::open_folder_in_explorer(&app, &target.to_string_lossy());
    }

    fs::create_dir_all(&output_dir).map_err(|e| e.to_string())?;
    crate::popup::open_folder_in_explorer(&app, &output_dir.to_string_lossy())
}
