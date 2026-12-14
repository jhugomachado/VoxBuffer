use std::sync::Mutex;

use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Manager, Wry};
use voxbuffer_core::{EngineStateKind, HotkeyAction};

use crate::hotkeys_bridge::execute_hotkey_action;

pub struct TrayHandles {
    pub toggle_continuous: Mutex<MenuItem<Wry>>,
    pub toggle_pause: Mutex<MenuItem<Wry>>,
}

pub fn setup_tray(app: &AppHandle) -> tauri::Result<()> {
    let open_item = MenuItem::with_id(app, "open", "Abrir VoxBuffer", true, None::<&str>)?;
    let save_buf_item = MenuItem::with_id(
        app,
        "save_buffer",
        "Salvar Buffer (Highlight)",
        true,
        None::<&str>,
    )?;
    let toggle_cont_item = MenuItem::with_id(
        app,
        "toggle_continuous",
        "Salvar e Continuar",
        true,
        None::<&str>,
    )?;
    let toggle_pause_item =
        MenuItem::with_id(app, "toggle_pause", "Pausar Microfone", true, None::<&str>)?;
    let quit_item = MenuItem::with_id(app, "quit", "Sair", true, None::<&str>)?;
    let sep1 = PredefinedMenuItem::separator(app)?;
    let sep2 = PredefinedMenuItem::separator(app)?;

    let menu = Menu::with_items(
        app,
        &[
            &open_item,
            &sep1,
            &save_buf_item,
            &toggle_cont_item,
            &toggle_pause_item,
            &sep2,
            &quit_item,
        ],
    )?;

    app.manage(TrayHandles {
        toggle_continuous: Mutex::new(toggle_cont_item),
        toggle_pause: Mutex::new(toggle_pause_item),
    });

    let mut builder = TrayIconBuilder::with_id("main-tray")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .tooltip("VoxBuffer — Buffer Contínuo Ativo")
        .on_menu_event(|app, event| match event.id.as_ref() {
            "open" => {
                if let Some(win) = app.get_webview_window("main") {
                    let _ = win.unminimize();
                    let _ = win.show();
                    let _ = win.set_focus();
                }
            }
            "save_buffer" => execute_hotkey_action(app, HotkeyAction::SaveBuffer),
            "toggle_continuous" => {
                execute_hotkey_action(app, HotkeyAction::ToggleContinuousRecording)
            }
            "toggle_pause" => execute_hotkey_action(app, HotkeyAction::TogglePauseBuffer),
            "quit" => {
                app.exit(0);
            }
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                let app = tray.app_handle();
                if let Some(win) = app.get_webview_window("main") {
                    let _ = win.unminimize();
                    let _ = win.show();
                    let _ = win.set_focus();
                }
            }
        });

    if let Some(icon) = app.default_window_icon() {
        builder = builder.icon(icon.clone());
    }

    builder.build(app)?;
    Ok(())
}

pub fn refresh_tray_labels(app: &AppHandle, state: EngineStateKind) {
    let Some(handles) = app.try_state::<TrayHandles>() else {
        return;
    };

    if let Ok(item) = handles.toggle_continuous.lock() {
        let label = if state == EngineStateKind::ContinuousRecording {
            "Parar Gravação Contínua"
        } else {
            "Salvar e Continuar"
        };
        let _ = item.set_text(label);
    }

    if let Ok(item) = handles.toggle_pause.lock() {
        let label = if state == EngineStateKind::Paused {
            "Retomar Microfone"
        } else {
            "Pausar Microfone"
        };
        let _ = item.set_text(label);
    };
}
