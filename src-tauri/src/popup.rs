use std::path::Path;
#[cfg(target_os = "windows")]
use std::os::windows::process::CommandExt;
#[cfg(target_os = "windows")]
use std::process::Command;

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager, PhysicalPosition, WebviewUrl, WebviewWindowBuilder};
#[cfg(not(target_os = "windows"))]
use tauri_plugin_opener::OpenerExt;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HighlightPopupPayload {
    pub file_name: String,
    pub file_path: String,
    pub folder_path: String,
    pub duration_sec: f64,
    pub seq: u64,
}

static POPUP_SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

/// Spawns or updates the bottom-right floating Highlight notification asynchronously
/// so it NEVER blocks or deadlocks the main WebView2 UI thread on Windows.
pub fn show_highlight_popup(
    app: &AppHandle,
    file_name: String,
    file_path: String,
    duration_sec: f64,
) {
    let folder_path = Path::new(&file_path)
        .parent()
        .map(|p| p.to_string_lossy().to_string())
        .unwrap_or_default();

    let payload = HighlightPopupPayload {
        file_name,
        file_path,
        folder_path,
        duration_sec,
        seq: POPUP_SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed),
    };

    if let Some(state) = app.try_state::<std::sync::Arc<crate::AppState>>() {
        *state.last_highlight_popup.lock().unwrap() = Some(payload.clone());
    }

    let app_handle = app.clone();
    std::thread::spawn(move || {
        let width = 370.0_f64;
        let height = 138.0_f64;

        if let Some(existing) = app_handle.get_webview_window("highlight-popup") {
            position_bottom_right(&app_handle, &existing, width, height);
            let _ = existing.show();
            let _ = existing.emit("voxbuffer://highlight-popup", &payload);
            return;
        }

        let builder = WebviewWindowBuilder::new(
            &app_handle,
            "highlight-popup",
            WebviewUrl::App("index.html?popup=highlight".into()),
        )
        .title("VoxBuffer — Highlight salvo")
        .inner_size(width, height)
        .resizable(false)
        .decorations(false)
        .always_on_top(true)
        .skip_taskbar(true)
        .focused(false)
        .visible(false);

        if let Ok(win) = builder.build() {
            position_bottom_right(&app_handle, &win, width, height);
            let _ = win.show();
            let _ = win.emit("voxbuffer://highlight-popup", &payload);
        }
    });
}

fn position_bottom_right(
    app: &AppHandle,
    win: &tauri::WebviewWindow,
    logical_w: f64,
    logical_h: f64,
) {
    if let Ok(Some(monitor)) = app.primary_monitor() {
        let scale = monitor.scale_factor();
        let mon_size = monitor.size();
        let mon_pos = monitor.position();
        let win_w = (logical_w * scale).round() as i32;
        let win_h = (logical_h * scale).round() as i32;
        let margin_x = (16.0 * scale).round() as i32;
        let margin_y = (58.0 * scale).round() as i32;

        let x = mon_pos.x + (mon_size.width as i32) - win_w - margin_x;
        let y = mon_pos.y + (mon_size.height as i32) - win_h - margin_y;
        let _ = win.set_position(PhysicalPosition::new(x.max(0), y.max(0)));
    }
}

pub fn open_folder_in_explorer(app: &AppHandle, folder_path: &str) -> Result<(), String> {
    #[cfg(target_os = "windows")]
    {
        let _ = app;
        let normalized = folder_path.replace('/', "\\");
        Command::new("explorer.exe")
            .arg(&normalized)
            .spawn()
            .map_err(|e| format!("Não foi possível abrir a pasta: {}", e))?;
        return Ok(());
    }

    #[cfg(not(target_os = "windows"))]
    {
        app.opener()
            .open_path(folder_path.to_string(), None::<&str>)
            .map_err(|e| e.to_string())
    }
}

pub fn reveal_file_in_explorer(app: &AppHandle, file_path: &str) -> Result<(), String> {
    let path = Path::new(file_path);

    #[cfg(target_os = "windows")]
    {
        let _ = app;
        let normalized = file_path.replace('/', "\\");
        if path.exists() {
            // Use raw_arg so Windows explorer.exe receives exact /select,"C:\path with spaces\file.wav"
            Command::new("explorer.exe")
                .raw_arg(format!("/select,\"{}\"", normalized))
                .spawn()
                .map_err(|e| format!("Não foi possível abrir o Explorer: {}", e))?;
            return Ok(());
        }
        let parent = path
            .parent()
            .map(|p| p.to_string_lossy().to_string())
            .unwrap_or(normalized);
        return open_folder_in_explorer(app, &parent);
    }

    #[cfg(not(target_os = "windows"))]
    {
        let target = if path.is_file() {
            path.parent().unwrap_or(path)
        } else {
            path
        };

        app.opener()
            .open_path(target.to_string_lossy().to_string(), None::<&str>)
            .map_err(|e| e.to_string())
    }
}
