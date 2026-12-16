use std::collections::{HashMap, HashSet};

use serde::{Deserialize, Serialize};
use thiserror::Error;

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Hash)]
#[serde(rename_all = "snake_case")]
pub enum HotkeyAction {
    SaveBuffer,
    ToggleContinuousRecording,
    QuickNote,
    TogglePauseBuffer,
}

impl HotkeyAction {
    pub fn all() -> [HotkeyAction; 4] {
        [
            HotkeyAction::SaveBuffer,
            HotkeyAction::ToggleContinuousRecording,
            HotkeyAction::QuickNote,
            HotkeyAction::TogglePauseBuffer,
        ]
    }
}

#[derive(Debug, Error, PartialEq, Eq)]
pub enum HotkeyError {
    #[error("Atalho vazio")]
    Empty,
    #[error("Tecla inválida ou não suportada no atalho '{0}'")]
    InvalidKey(String),
    #[error("A tecla '{0}' precisa ser combinada com Ctrl, Alt ou Shift para não atrapalhar sua digitação")]
    MissingModifier(String),
    #[error("Atalho duplicado: '{0}' já está em uso por outra ação")]
    DuplicateBinding(String),
}

pub fn default_hotkeys() -> HashMap<HotkeyAction, String> {
    let mut map = HashMap::new();
    map.insert(HotkeyAction::SaveBuffer, "Ctrl+Alt+B".to_string());
    map.insert(
        HotkeyAction::ToggleContinuousRecording,
        "Ctrl+Alt+R".to_string(),
    );
    map.insert(HotkeyAction::QuickNote, "Ctrl+Alt+N".to_string());
    map.insert(HotkeyAction::TogglePauseBuffer, "Ctrl+Alt+M".to_string());
    map
}

/// Returns true if a normalized key token can safely be bound as a standalone
/// global hotkey without requiring Ctrl/Alt/Shift modifiers.
pub fn is_single_key_allowed(normalized_key: &str) -> bool {
    if is_fn_key(normalized_key) {
        return true;
    }
    matches!(
        normalized_key,
        "NumLock"
            | "ScrollLock"
            | "Pause"
            | "Insert"
            | "PrintScreen"
            | "LaunchApp1"
            | "LaunchApp2"
            | "LaunchMail"
            | "BrowserHome"
            | "BrowserSearch"
            | "AudioVolumeMute"
            | "AudioVolumeDown"
            | "AudioVolumeUp"
            | "MediaPlayPause"
            | "MediaStop"
            | "MediaTrackNext"
            | "MediaTrackPrevious"
            | "Numpad0"
            | "Numpad1"
            | "Numpad2"
            | "Numpad3"
            | "Numpad4"
            | "Numpad5"
            | "Numpad6"
            | "Numpad7"
            | "Numpad8"
            | "Numpad9"
            | "NumpadAdd"
            | "NumpadSubtract"
            | "NumpadMultiply"
            | "NumpadDivide"
            | "NumpadDecimal"
    )
}

/// Normalizes an accelerator string such as `control + alt + b` -> `Ctrl+Alt+B`,
/// or a standalone special key such as `LaunchApp2` (Calculator) / `NumLock` / `F9`.
pub fn normalize_accelerator(raw: &str) -> Result<String, HotkeyError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(HotkeyError::Empty);
    }

    let mut has_ctrl = false;
    let mut has_alt = false;
    let mut has_shift = false;
    let mut has_super = false;
    let mut primary_key: Option<String> = None;

    for part in trimmed.split('+') {
        let token = part.trim();
        if token.is_empty() {
            return Err(HotkeyError::InvalidKey(trimmed.to_string()));
        }
        let lower = token.to_ascii_lowercase();
        match lower.as_str() {
            "ctrl" | "control" | "commandorcontrol" | "cmdorctrl" => has_ctrl = true,
            "alt" | "option" => has_alt = true,
            "shift" => has_shift = true,
            "super" | "win" | "windows" | "meta" | "cmd" | "command" => has_super = true,
            _ => {
                if primary_key.is_some() {
                    return Err(HotkeyError::InvalidKey(trimmed.to_string()));
                }
                primary_key = Some(normalize_primary_key(token)?);
            }
        }
    }

    let key = primary_key.ok_or_else(|| HotkeyError::InvalidKey(trimmed.to_string()))?;
    let has_modifier = has_ctrl || has_alt || has_shift || has_super;

    if !has_modifier && !is_single_key_allowed(&key) {
        return Err(HotkeyError::MissingModifier(trimmed.to_string()));
    }

    let mut parts = Vec::new();
    if has_ctrl {
        parts.push("Ctrl".to_string());
    }
    if has_alt {
        parts.push("Alt".to_string());
    }
    if has_shift {
        parts.push("Shift".to_string());
    }
    if has_super {
        parts.push("Super".to_string());
    }
    parts.push(key);

    Ok(parts.join("+"))
}

fn is_fn_key(normalized_key: &str) -> bool {
    if let Some(rest) = normalized_key.strip_prefix('F') {
        if let Ok(num) = rest.parse::<u8>() {
            return (1..=24).contains(&num);
        }
    }
    false
}

fn normalize_primary_key(token: &str) -> Result<String, HotkeyError> {
    let lower = token.to_ascii_lowercase();
    if lower.len() == 1 {
        let ch = lower.chars().next().unwrap();
        if ch.is_ascii_alphanumeric() {
            return Ok(ch.to_ascii_uppercase().to_string());
        }
    }

    if let Some(rest) = lower.strip_prefix('f') {
        if let Ok(num) = rest.parse::<u8>() {
            if (1..=24).contains(&num) {
                return Ok(format!("F{}", num));
            }
        }
    }

    let canonical = match lower.as_str() {
        "space" | " " => "Space",
        "enter" | "return" => "Enter",
        "tab" => "Tab",
        "backspace" => "Backspace",
        "escape" | "esc" => "Escape",
        "insert" => "Insert",
        "delete" | "del" => "Delete",
        "home" => "Home",
        "end" => "End",
        "pageup" => "PageUp",
        "pagedown" => "PageDown",
        "up" | "arrowup" => "Up",
        "down" | "arrowdown" => "Down",
        "left" | "arrowleft" => "Left",
        "right" | "arrowright" => "Right",
        "comma" | "," => "Comma",
        "period" | "." => "Period",
        "slash" | "/" => "Slash",
        "backslash" | "\\" => "Backslash",
        "minus" | "-" => "Minus",
        "equal" | "=" => "Equal",
        "pause" | "pausebreak" => "Pause",
        "printscreen" => "PrintScreen",
        "scrolllock" => "ScrollLock",
        "numlock" => "NumLock",
        "capslock" => "CapsLock",
        "launchapp2" | "launchcalculator" | "calculator" | "calc" => "LaunchApp2",
        "launchapp1" | "launchmycomputer" => "LaunchApp1",
        "launchmail" | "mail" => "LaunchMail",
        "browserhome" => "BrowserHome",
        "browsersearch" => "BrowserSearch",
        "audiovolumemute" | "volumemute" => "AudioVolumeMute",
        "audiovolumedown" | "volumedown" => "AudioVolumeDown",
        "audiovolumeup" | "volumeup" => "AudioVolumeUp",
        "mediaplaypause" => "MediaPlayPause",
        "mediastop" => "MediaStop",
        "mediatracknext" => "MediaTrackNext",
        "mediatrackprevious" | "mediatrackprev" => "MediaTrackPrevious",
        "num0" | "numpad0" => "Numpad0",
        "num1" | "numpad1" => "Numpad1",
        "num2" | "numpad2" => "Numpad2",
        "num3" | "numpad3" => "Numpad3",
        "num4" | "numpad4" => "Numpad4",
        "num5" | "numpad5" => "Numpad5",
        "num6" | "numpad6" => "Numpad6",
        "num7" | "numpad7" => "Numpad7",
        "num8" | "numpad8" => "Numpad8",
        "num9" | "numpad9" => "Numpad9",
        "numpadadd" | "numadd" => "NumpadAdd",
        "numpadsubtract" | "numsubtract" => "NumpadSubtract",
        "numpadmultiply" | "nummultiply" => "NumpadMultiply",
        "numpaddivide" | "numdivide" => "NumpadDivide",
        "numpaddecimal" | "numdecimal" => "NumpadDecimal",
        _ => return Err(HotkeyError::InvalidKey(token.to_string())),
    };

    Ok(canonical.to_string())
}

/// Validates and normalizes a complete hotkey map, ensuring no duplicate bindings exist.
pub fn validate_hotkey_map(
    map: &HashMap<HotkeyAction, String>,
) -> Result<HashMap<HotkeyAction, String>, HotkeyError> {
    let mut normalized = HashMap::new();
    let mut seen = HashSet::new();

    for action in HotkeyAction::all() {
        let raw = map.get(&action).ok_or(HotkeyError::Empty)?;
        let norm = normalize_accelerator(raw)?;
        if !seen.insert(norm.clone()) {
            return Err(HotkeyError::DuplicateBinding(norm));
        }
        normalized.insert(action, norm);
    }

    Ok(normalized)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_valid_accelerators_and_single_special_keys() {
        assert_eq!(
            normalize_accelerator("shift + ctrl + alt + b").unwrap(),
            "Ctrl+Alt+Shift+B"
        );
        assert_eq!(normalize_accelerator("CommandOrControl+n").unwrap(), "Ctrl+N");
        assert_eq!(normalize_accelerator("F9").unwrap(), "F9");
        assert_eq!(normalize_accelerator("NumLock").unwrap(), "NumLock");
        assert_eq!(normalize_accelerator("Calculator").unwrap(), "LaunchApp2");
        assert_eq!(normalize_accelerator("LaunchApp2").unwrap(), "LaunchApp2");
        assert_eq!(normalize_accelerator("Pause").unwrap(), "Pause");
        assert_eq!(normalize_accelerator("Insert").unwrap(), "Insert");
    }

    #[test]
    fn rejects_unmodified_typing_key_and_duplicates() {
        assert_eq!(
            normalize_accelerator("b"),
            Err(HotkeyError::MissingModifier("b".into()))
        );

        let mut map = default_hotkeys();
        map.insert(HotkeyAction::QuickNote, "ctrl + alt + b".into());
        assert_eq!(
            validate_hotkey_map(&map),
            Err(HotkeyError::DuplicateBinding("Ctrl+Alt+B".into()))
        );
    }
}
