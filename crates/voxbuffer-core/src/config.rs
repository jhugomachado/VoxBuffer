use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::hotkeys::{default_hotkeys, validate_hotkey_map, HotkeyAction, HotkeyError};

#[derive(Debug, Error)]
pub enum SettingsError {
    #[error("Erro de atalho de teclado: {0}")]
    Hotkey(#[from] HotkeyError),
    #[error("Diretório de saída inválido")]
    InvalidOutputDir,
    #[error("Erro de E/S nas configurações: {0}")]
    Io(#[from] std::io::Error),
    #[error("Erro ao processar JSON de configurações: {0}")]
    Json(#[from] serde_json::Error),
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum AudioFormat {
    Mp3,
    Wav,
}

impl Default for AudioFormat {
    fn default() -> Self {
        AudioFormat::Mp3
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct AppSettings {
    pub buffer_minutes: u32,
    pub selected_device_id: Option<String>,
    pub gain_db: f32,
    pub soft_limiter: bool,
    pub high_pass_filter: bool,
    pub voice_enhance: bool,
    pub audio_format: AudioFormat,
    pub output_dir: PathBuf,
    pub hotkeys: HashMap<HotkeyAction, String>,
    pub minimize_to_tray: bool,
    pub auto_start: bool,
    pub sound_feedback: bool,
    pub theme: String,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            buffer_minutes: 5,
            selected_device_id: None,
            gain_db: 6.0,
            soft_limiter: false,
            high_pass_filter: false,
            voice_enhance: false,
            audio_format: AudioFormat::Mp3,
            output_dir: PathBuf::from("VoxBuffer"),
            hotkeys: default_hotkeys(),
            minimize_to_tray: true,
            auto_start: true,
            sound_feedback: true,
            theme: "dark".to_string(),
        }
    }
}

impl AppSettings {
    pub fn with_default_output_dir(output_dir: PathBuf) -> Self {
        Self {
            output_dir,
            ..Self::default()
        }
    }

    pub fn validate(&mut self) -> Result<(), SettingsError> {
        self.buffer_minutes = self.buffer_minutes.clamp(1, 60);
        if !self.gain_db.is_finite() {
            self.gain_db = 0.0;
        }
        self.gain_db = self.gain_db.clamp(-12.0, 30.0);

        if self.output_dir.as_os_str().is_empty() {
            return Err(SettingsError::InvalidOutputDir);
        }

        let defaults = default_hotkeys();
        for action in HotkeyAction::all() {
            self.hotkeys
                .entry(action)
                .or_insert_with(|| defaults[&action].clone());
        }
        self.hotkeys = validate_hotkey_map(&self.hotkeys)?;

        if self.theme != "light" {
            self.theme = "dark".to_string();
        }
        Ok(())
    }

    pub fn load_or_create(
        config_path: &Path,
        default_output_dir: &Path,
    ) -> Result<Self, SettingsError> {
        if config_path.exists() {
            let bytes = fs::read(config_path)?;
            let mut settings: AppSettings = serde_json::from_slice(&bytes)?;
            if settings.output_dir.as_os_str().is_empty() {
                settings.output_dir = default_output_dir.to_path_buf();
            }
            settings.validate()?;
            return Ok(settings);
        }

        let mut settings = Self::with_default_output_dir(default_output_dir.to_path_buf());
        settings.validate()?;
        settings.save(config_path)?;
        Ok(settings)
    }

    pub fn save(&self, config_path: &Path) -> Result<(), SettingsError> {
        if let Some(parent) = config_path.parent() {
            fs::create_dir_all(parent)?;
        }
        let json = serde_json::to_vec_pretty(self)?;
        fs::write(config_path, json)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn clamps_values_and_persists_settings() {
        let dir = tempdir().unwrap();
        let cfg_path = dir.path().join("settings.json");
        let out_dir = dir.path().join("recordings");

        let mut s = AppSettings::load_or_create(&cfg_path, &out_dir).unwrap();
        assert_eq!(s.buffer_minutes, 5);
        assert!(cfg_path.exists());

        s.buffer_minutes = 120;
        s.gain_db = 99.0;
        s.validate().unwrap();
        assert_eq!(s.buffer_minutes, 60);
        assert_eq!(s.gain_db, 30.0);

        s.save(&cfg_path).unwrap();
        let reloaded = AppSettings::load_or_create(&cfg_path, &out_dir).unwrap();
        assert_eq!(reloaded.buffer_minutes, 60);
    }
}
