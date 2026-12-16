#[cfg(target_os = "windows")]
use std::collections::HashMap;

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager};
use voxbuffer_core::{ActionFeedback, ActionKind, EngineStateKind, HotkeyAction};

use crate::popup::show_highlight_popup;
use crate::tray::refresh_tray_labels;
use crate::AppState;

#[allow(dead_code)]
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct KeyTestedPayload {
    pub accelerator: String,
    pub label: String,
    pub allowed: bool,
    pub warning: Option<String>,
}

pub fn execute_hotkey_action(app: &AppHandle, action: HotkeyAction) {
    let state = app.state::<std::sync::Arc<AppState>>();

    match action {
        HotkeyAction::SaveBuffer => match state.engine.save_buffer_only() {
            Ok(session) => {
                let file_path = session.saved_path.clone().unwrap_or_default();
                show_highlight_popup(
                    app,
                    session.audio_file.clone(),
                    file_path.clone(),
                    session.duration_sec,
                );
                let _ = app.emit("voxbuffer://sessions-changed", ());
                let _ = app.emit(
                    "voxbuffer://action-feedback",
                    ActionFeedback {
                        kind: ActionKind::BufferSaved,
                        message: format!("Highlight salvo: {}", session.audio_file),
                        session_id: Some(session.id),
                        file_path: Some(file_path),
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
                        file_path: None,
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
                                message: format!("Reunião encerrada e salva: {}", session.title),
                                session_id: Some(session.id),
                                file_path: session.saved_path.clone(),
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
                                file_path: None,
                            },
                        );
                    }
                }
            } else {
                match state.engine.start_continuous_from_buffer() {
                    Ok(session) => {
                        refresh_tray_labels(app, EngineStateKind::ContinuousRecording);
                        if let Some(win) = app.get_webview_window("main") {
                            let _ = win.unminimize();
                            let _ = win.show();
                            let _ = win.set_focus();
                        }
                        let _ = app.emit("voxbuffer://sessions-changed", ());
                        let _ = app.emit(
                            "voxbuffer://action-feedback",
                            ActionFeedback {
                                kind: ActionKind::ContinuousStarted,
                                message: "Modo Reunião iniciado".to_string(),
                                session_id: Some(session.id),
                                file_path: session.saved_path.clone(),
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
                                file_path: None,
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
                    (ActionKind::MicPaused, "Microfone pausado".to_string())
                } else {
                    (ActionKind::MicResumed, "Microfone retomado".to_string())
                };
                let _ = app.emit(
                    "voxbuffer://action-feedback",
                    ActionFeedback {
                        kind,
                        message: msg,
                        session_id: None,
                        file_path: None,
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
                        file_path: None,
                    },
                );
            }
        },
    }
}

#[cfg(target_os = "windows")]
mod platform {
    use super::*;
    use std::ptr;
    use std::sync::{Arc, Mutex, OnceLock};
    use std::thread;

    use crossbeam_channel::{unbounded, Sender};
    use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
    use windows_sys::Win32::UI::WindowsAndMessaging::*;

    const WM_SYNC_HOTKEYS: u32 = WM_APP + 10;
    const WM_SET_TESTER: u32 = WM_APP + 11;

    struct PendingSync {
        suspended: bool,
        hotkeys: HashMap<HotkeyAction, String>,
        reply: Sender<Result<(), String>>,
    }

    struct WinHotkeyService {
        hwnd: isize,
        pending_sync: Arc<Mutex<Option<PendingSync>>>,
    }

    static SERVICE: OnceLock<WinHotkeyService> = OnceLock::new();
    static HOOK_APP: OnceLock<AppHandle> = OnceLock::new();

    fn ensure_service(app: &AppHandle) -> &'static WinHotkeyService {
        let _ = HOOK_APP.set(app.clone());
        SERVICE.get_or_init(|| {
            let pending_sync: Arc<Mutex<Option<PendingSync>>> = Arc::new(Mutex::new(None));
            let pending_clone = pending_sync.clone();
            let app_clone = app.clone();
            let (ready_tx, ready_rx) = unbounded::<isize>();

            thread::Builder::new()
                .name("voxbuffer-win32-hotkeys".into())
                .spawn(move || unsafe {
                    run_win32_loop(app_clone, pending_clone, ready_tx);
                })
                .expect("failed to spawn Win32 hotkey thread");

            let hwnd = ready_rx.recv().unwrap_or(0);
            WinHotkeyService { hwnd, pending_sync }
        })
    }

    pub fn sync(app: &AppHandle, state: &AppState) -> Result<(), String> {
        let svc = ensure_service(app);
        if svc.hwnd == 0 {
            return Err("Falha ao inicializar serviço de atalhos do Windows.".to_string());
        }
        let suspended = *state.hotkeys_suspended.lock().unwrap();
        let hotkeys = state.settings.lock().unwrap().hotkeys.clone();
        let (tx, rx) = unbounded();
        {
            *svc.pending_sync.lock().unwrap() = Some(PendingSync {
                suspended,
                hotkeys,
                reply: tx,
            });
        }
        unsafe {
            PostMessageW(svc.hwnd as HWND, WM_SYNC_HOTKEYS, 0, 0);
        }
        rx.recv()
            .unwrap_or_else(|_| Err("Falha ao comunicar com serviço de atalhos.".to_string()))
    }

    pub fn set_key_tester(app: &AppHandle, active: bool) {
        let svc = ensure_service(app);
        if svc.hwnd != 0 {
            unsafe {
                PostMessageW(svc.hwnd as HWND, WM_SET_TESTER, usize::from(active), 0);
            }
        }
    }

    unsafe fn run_win32_loop(
        app: AppHandle,
        pending_sync: Arc<Mutex<Option<PendingSync>>>,
        ready_tx: Sender<isize>,
    ) {
        let class_name: Vec<u16> = "VoxBufferHotkeyWnd\0".encode_utf16().collect();
        let hinstance = GetModuleHandleW(ptr::null());

        let wc = WNDCLASSW {
            lpfnWndProc: Some(DefWindowProcW),
            hInstance: hinstance,
            lpszClassName: class_name.as_ptr(),
            ..std::mem::zeroed()
        };
        RegisterClassW(&wc);

        let hwnd = CreateWindowExW(
            0,
            class_name.as_ptr(),
            ptr::null(),
            0,
            0,
            0,
            0,
            0,
            HWND_MESSAGE,
            ptr::null_mut(),
            hinstance,
            ptr::null(),
        );

        let _ = ready_tx.send(hwnd as isize);
        if hwnd.is_null() {
            return;
        }

        let mut registered_ids: HashMap<i32, HotkeyAction> = HashMap::new();
        let mut ll_hook: HHOOK = ptr::null_mut();
        let mut msg: MSG = std::mem::zeroed();

        while GetMessageW(&mut msg, ptr::null_mut(), 0, 0) > 0 {
            if msg.message == WM_HOTKEY {
                let id = msg.wParam as i32;
                if let Some(&action) = registered_ids.get(&id) {
                    let app_h = app.clone();
                    thread::spawn(move || {
                        execute_hotkey_action(&app_h, action);
                    });
                }
            } else if msg.message == WM_SYNC_HOTKEYS {
                let req = pending_sync.lock().unwrap().take();
                if let Some(req) = req {
                    for &id in registered_ids.keys() {
                        UnregisterHotKey(hwnd, id);
                    }
                    registered_ids.clear();

                    let mut res = Ok(());
                    if !req.suspended {
                        for (idx, action) in HotkeyAction::all().iter().enumerate() {
                            let Some(accel) = req.hotkeys.get(action) else {
                                continue;
                            };
                            match parse_win32_hotkey(accel) {
                                Some((mods, vk)) => {
                                    let id = (idx as i32) + 1;
                                    if RegisterHotKey(hwnd, id, mods | MOD_NOREPEAT, vk as u32) == 0
                                    {
                                        res = Err(format!(
                                            "O Windows não permitiu usar a tecla '{}' (pode estar em uso por outro programa).",
                                            accel
                                        ));
                                        break;
                                    }
                                    registered_ids.insert(id, *action);
                                }
                                None => {
                                    res = Err(format!("Tecla '{}' não suportada no Windows.", accel));
                                    break;
                                }
                            }
                        }
                    }
                    let _ = req.reply.send(res);
                }
            } else if msg.message == WM_SET_TESTER {
                let active = msg.wParam != 0;
                if active && ll_hook.is_null() {
                    ll_hook = SetWindowsHookExW(
                        WH_KEYBOARD_LL,
                        Some(low_level_keyboard_proc),
                        hinstance,
                        0,
                    );
                } else if !active && !ll_hook.is_null() {
                    UnhookWindowsHookEx(ll_hook);
                    ll_hook = ptr::null_mut();
                }
            } else {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }

        if !ll_hook.is_null() {
            UnhookWindowsHookEx(ll_hook);
        }
        for &id in registered_ids.keys() {
            UnregisterHotKey(hwnd, id);
        }
        DestroyWindow(hwnd);
    }

    unsafe extern "system" fn low_level_keyboard_proc(
        code: i32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        if code == HC_ACTION as i32
            && (wparam as u32 == WM_KEYDOWN || wparam as u32 == WM_SYSKEYDOWN)
        {
            let kb = &*(lparam as *const KBDLLHOOKSTRUCT);
            let vk = kb.vkCode as u16;

            // Let Escape pass through or cancel cleanly
            if vk == VK_ESCAPE {
                return CallNextHookEx(ptr::null_mut(), code, wparam, lparam);
            }

            // Ignore pure modifier presses
            if matches!(
                vk,
                VK_CONTROL
                    | VK_LCONTROL
                    | VK_RCONTROL
                    | VK_MENU
                    | VK_LMENU
                    | VK_RMENU
                    | VK_SHIFT
                    | VK_LSHIFT
                    | VK_RSHIFT
                    | VK_LWIN
                    | VK_RWIN
            ) {
                return CallNextHookEx(ptr::null_mut(), code, wparam, lparam);
            }

            if let Some((token, friendly, warning)) = vk_to_token_and_label(vk) {
                let ctrl = (GetAsyncKeyState(VK_CONTROL as i32) as u16 & 0x8000) != 0;
                let alt = (GetAsyncKeyState(VK_MENU as i32) as u16 & 0x8000) != 0;
                let shift = (GetAsyncKeyState(VK_SHIFT as i32) as u16 & 0x8000) != 0;
                let win = ((GetAsyncKeyState(VK_LWIN as i32) as u16 & 0x8000) != 0)
                    || ((GetAsyncKeyState(VK_RWIN as i32) as u16 & 0x8000) != 0);

                let mut parts = Vec::new();
                let mut label_parts = Vec::new();
                if ctrl {
                    parts.push("Ctrl");
                    label_parts.push("Ctrl");
                }
                if alt {
                    parts.push("Alt");
                    label_parts.push("Alt");
                }
                if shift {
                    parts.push("Shift");
                    label_parts.push("Shift");
                }
                if win {
                    parts.push("Super");
                    label_parts.push("Win");
                }
                parts.push(token);
                label_parts.push(friendly);

                let accelerator = parts.join("+");
                let label = label_parts.join(" + ");
                let allowed = !parts.is_empty()
                    && (ctrl || alt || shift || win || voxbuffer_core::is_single_key_allowed(token));

                if let Some(app) = HOOK_APP.get() {
                    let _ = app.emit(
                        "voxbuffer://key-tested",
                        KeyTestedPayload {
                            accelerator,
                            label,
                            allowed,
                            warning: warning.map(|s| s.to_string()),
                        },
                    );
                }

                // Consume key while tester is active (prevents Calculator/Media/NumLock from triggering OS action)
                return 1;
            }
        }

        CallNextHookEx(ptr::null_mut(), code, wparam, lparam)
    }

    fn parse_win32_hotkey(accel: &str) -> Option<(u32, u16)> {
        let mut mods: u32 = 0;
        let mut key_token = "";
        for part in accel.split('+') {
            let t = part.trim();
            match t.to_ascii_lowercase().as_str() {
                "ctrl" | "control" => mods |= MOD_CONTROL,
                "alt" => mods |= MOD_ALT,
                "shift" => mods |= MOD_SHIFT,
                "super" | "win" => mods |= MOD_WIN,
                _ => key_token = t,
            }
        }
        let vk = token_to_vk(key_token)?;
        Some((mods, vk))
    }

    fn token_to_vk(token: &str) -> Option<u16> {
        if token.len() == 1 {
            let b = token.as_bytes()[0].to_ascii_uppercase();
            if b.is_ascii_uppercase() || b.is_ascii_digit() {
                return Some(b as u16);
            }
        }
        Some(match token {
            "F1" => VK_F1,
            "F2" => VK_F2,
            "F3" => VK_F3,
            "F4" => VK_F4,
            "F5" => VK_F5,
            "F6" => VK_F6,
            "F7" => VK_F7,
            "F8" => VK_F8,
            "F9" => VK_F9,
            "F10" => VK_F10,
            "F11" => VK_F11,
            "F12" => VK_F12,
            "F13" => VK_F13,
            "F14" => VK_F14,
            "F15" => VK_F15,
            "F16" => VK_F16,
            "F17" => VK_F17,
            "F18" => VK_F18,
            "F19" => VK_F19,
            "F20" => VK_F20,
            "F21" => VK_F21,
            "F22" => VK_F22,
            "F23" => VK_F23,
            "F24" => VK_F24,
            "NumLock" => VK_NUMLOCK,
            "ScrollLock" => VK_SCROLL,
            "Pause" => VK_PAUSE,
            "Insert" => VK_INSERT,
            "PrintScreen" => VK_SNAPSHOT,
            "LaunchApp2" => VK_LAUNCH_APP2,
            "LaunchApp1" => VK_LAUNCH_APP1,
            "LaunchMail" => VK_LAUNCH_MAIL,
            "BrowserHome" => VK_BROWSER_HOME,
            "BrowserSearch" => VK_BROWSER_SEARCH,
            "AudioVolumeMute" => VK_VOLUME_MUTE,
            "AudioVolumeDown" => VK_VOLUME_DOWN,
            "AudioVolumeUp" => VK_VOLUME_UP,
            "MediaPlayPause" => VK_MEDIA_PLAY_PAUSE,
            "MediaStop" => VK_MEDIA_STOP,
            "MediaTrackNext" => VK_MEDIA_NEXT_TRACK,
            "MediaTrackPrevious" => VK_MEDIA_PREV_TRACK,
            "Numpad0" => VK_NUMPAD0,
            "Numpad1" => VK_NUMPAD1,
            "Numpad2" => VK_NUMPAD2,
            "Numpad3" => VK_NUMPAD3,
            "Numpad4" => VK_NUMPAD4,
            "Numpad5" => VK_NUMPAD5,
            "Numpad6" => VK_NUMPAD6,
            "Numpad7" => VK_NUMPAD7,
            "Numpad8" => VK_NUMPAD8,
            "Numpad9" => VK_NUMPAD9,
            "NumpadAdd" => VK_ADD,
            "NumpadSubtract" => VK_SUBTRACT,
            "NumpadMultiply" => VK_MULTIPLY,
            "NumpadDivide" => VK_DIVIDE,
            "NumpadDecimal" => VK_DECIMAL,
            "Space" => VK_SPACE,
            "Enter" => VK_RETURN,
            "Tab" => VK_TAB,
            "Backspace" => VK_BACK,
            "Delete" => VK_DELETE,
            "Home" => VK_HOME,
            "End" => VK_END,
            "PageUp" => VK_PRIOR,
            "PageDown" => VK_NEXT,
            "Up" => VK_UP,
            "Down" => VK_DOWN,
            "Left" => VK_LEFT,
            "Right" => VK_RIGHT,
            "Comma" => VK_OEM_COMMA,
            "Period" => VK_OEM_PERIOD,
            "Minus" => VK_OEM_MINUS,
            "Equal" => VK_OEM_PLUS,
            "Slash" => VK_OEM_2,
            "Backslash" => VK_OEM_5,
            _ => return None,
        })
    }

    fn vk_to_token_and_label(vk: u16) -> Option<(&'static str, &'static str, Option<&'static str>)> {
        let entry = match vk {
            VK_LAUNCH_APP2 => ("LaunchApp2", "Tecla Calculadora", None),
            VK_LAUNCH_APP1 => ("LaunchApp1", "Tecla Meu Computador", None),
            VK_LAUNCH_MAIL => ("LaunchMail", "Tecla E-mail", None),
            VK_BROWSER_HOME => ("BrowserHome", "Tecla Início (Navegador)", None),
            VK_BROWSER_SEARCH => ("BrowserSearch", "Tecla Busca", None),
            VK_NUMLOCK => (
                "NumLock",
                "Num Lock",
                Some("Funciona como atalho global; no teclado do notebook o LED do NumLock ainda pode alternar."),
            ),
            VK_SCROLL => ("ScrollLock", "Scroll Lock", None),
            VK_PAUSE => ("Pause", "Pause / Break", None),
            VK_INSERT => ("Insert", "Insert", None),
            VK_SNAPSHOT => ("PrintScreen", "Print Screen", None),
            VK_VOLUME_MUTE => ("AudioVolumeMute", "Mudo (Áudio)", None),
            VK_VOLUME_DOWN => ("AudioVolumeDown", "Volume -", None),
            VK_VOLUME_UP => ("AudioVolumeUp", "Volume +", None),
            VK_MEDIA_PLAY_PAUSE => ("MediaPlayPause", "Play / Pause (Mídia)", None),
            VK_MEDIA_STOP => ("MediaStop", "Stop (Mídia)", None),
            VK_MEDIA_NEXT_TRACK => ("MediaTrackNext", "Próxima Faixa", None),
            VK_MEDIA_PREV_TRACK => ("MediaTrackPrevious", "Faixa Anterior", None),
            VK_F1 => ("F1", "F1", None),
            VK_F2 => ("F2", "F2", None),
            VK_F3 => ("F3", "F3", None),
            VK_F4 => ("F4", "F4", None),
            VK_F5 => ("F5", "F5", None),
            VK_F6 => ("F6", "F6", None),
            VK_F7 => ("F7", "F7", None),
            VK_F8 => ("F8", "F8", None),
            VK_F9 => ("F9", "F9", None),
            VK_F10 => ("F10", "F10", None),
            VK_F11 => ("F11", "F11", None),
            VK_F12 => ("F12", "F12", None),
            VK_F13 => ("F13", "F13", None),
            VK_F14 => ("F14", "F14", None),
            VK_F15 => ("F15", "F15", None),
            VK_F16 => ("F16", "F16", None),
            VK_F17 => ("F17", "F17", None),
            VK_F18 => ("F18", "F18", None),
            VK_F19 => ("F19", "F19", None),
            VK_F20 => ("F20", "F20", None),
            VK_F21 => ("F21", "F21", None),
            VK_F22 => ("F22", "F22", None),
            VK_F23 => ("F23", "F23", None),
            VK_F24 => ("F24", "F24", None),
            VK_NUMPAD0 => ("Numpad0", "Num 0", None),
            VK_NUMPAD1 => ("Numpad1", "Num 1", None),
            VK_NUMPAD2 => ("Numpad2", "Num 2", None),
            VK_NUMPAD3 => ("Numpad3", "Num 3", None),
            VK_NUMPAD4 => ("Numpad4", "Num 4", None),
            VK_NUMPAD5 => ("Numpad5", "Num 5", None),
            VK_NUMPAD6 => ("Numpad6", "Num 6", None),
            VK_NUMPAD7 => ("Numpad7", "Num 7", None),
            VK_NUMPAD8 => ("Numpad8", "Num 8", None),
            VK_NUMPAD9 => ("Numpad9", "Num 9", None),
            VK_ADD => ("NumpadAdd", "Num +", None),
            VK_SUBTRACT => ("NumpadSubtract", "Num -", None),
            VK_MULTIPLY => ("NumpadMultiply", "Num *", None),
            VK_DIVIDE => ("NumpadDivide", "Num /", None),
            VK_DECIMAL => ("NumpadDecimal", "Num ,", None),
            VK_SPACE => ("Space", "Espaço", None),
            VK_RETURN => ("Enter", "Enter", None),
            VK_TAB => ("Tab", "Tab", None),
            VK_BACK => ("Backspace", "Backspace", None),
            VK_DELETE => ("Delete", "Delete", None),
            VK_HOME => ("Home", "Home", None),
            VK_END => ("End", "End", None),
            VK_PRIOR => ("PageUp", "Page Up", None),
            VK_NEXT => ("PageDown", "Page Down", None),
            VK_UP => ("Up", "Seta Cima", None),
            VK_DOWN => ("Down", "Seta Baixo", None),
            VK_LEFT => ("Left", "Seta Esquerda", None),
            VK_RIGHT => ("Right", "Seta Direita", None),
            0x41 => ("A", "A", None),
            0x42 => ("B", "B", None),
            0x43 => ("C", "C", None),
            0x44 => ("D", "D", None),
            0x45 => ("E", "E", None),
            0x46 => ("F", "F", None),
            0x47 => ("G", "G", None),
            0x48 => ("H", "H", None),
            0x49 => ("I", "I", None),
            0x4A => ("J", "J", None),
            0x4B => ("K", "K", None),
            0x4C => ("L", "L", None),
            0x4D => ("M", "M", None),
            0x4E => ("N", "N", None),
            0x4F => ("O", "O", None),
            0x50 => ("P", "P", None),
            0x51 => ("Q", "Q", None),
            0x52 => ("R", "R", None),
            0x53 => ("S", "S", None),
            0x54 => ("T", "T", None),
            0x55 => ("U", "U", None),
            0x56 => ("V", "V", None),
            0x57 => ("W", "W", None),
            0x58 => ("X", "X", None),
            0x59 => ("Y", "Y", None),
            0x5A => ("Z", "Z", None),
            0x30 => ("0", "0", None),
            0x31 => ("1", "1", None),
            0x32 => ("2", "2", None),
            0x33 => ("3", "3", None),
            0x34 => ("4", "4", None),
            0x35 => ("5", "5", None),
            0x36 => ("6", "6", None),
            0x37 => ("7", "7", None),
            0x38 => ("8", "8", None),
            0x39 => ("9", "9", None),
            _ => return None,
        };
        Some(entry)
    }
}

#[cfg(not(target_os = "windows"))]
mod platform {
    use super::*;
    use tauri_plugin_global_shortcut::{GlobalShortcutExt, ShortcutState};

    pub fn sync(app: &AppHandle, state: &AppState) -> Result<(), String> {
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
            // On Linux fallback, skip Windows-only LaunchApp keys gracefully
            if accel.contains("Launch") || accel.contains("Browser") {
                continue;
            }
            gs.on_shortcut(accel.as_str(), move |app_handle, _shortcut, event| {
                if event.state == ShortcutState::Pressed {
                    execute_hotkey_action(app_handle, action);
                }
            })
            .map_err(|e| format!("Falha ao registrar atalho '{}': {}", accel, e))?;
        }
        Ok(())
    }

    pub fn set_key_tester(_app: &AppHandle, _active: bool) {}
}

pub fn sync_global_shortcuts(app: &AppHandle, state: &AppState) -> Result<(), String> {
    platform::sync(app, state)
}

pub fn set_key_tester_active(app: &AppHandle, active: bool) {
    platform::set_key_tester(app, active);
}
