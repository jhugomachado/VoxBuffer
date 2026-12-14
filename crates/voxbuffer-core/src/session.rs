use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};

use chrono::{DateTime, Local, Utc};
use serde::{Deserialize, Serialize};
use thiserror::Error;

#[derive(Debug, Error)]
pub enum SessionError {
    #[error("ID de sessão inválido: {0}")]
    InvalidSessionId(String),
    #[error("Sessão não encontrada: {0}")]
    NotFound(String),
    #[error("Erro de E/S ao manipular sessão: {0}")]
    Io(#[from] std::io::Error),
    #[error("Erro ao serializar/desserializar sessão: {0}")]
    Json(#[from] serde_json::Error),
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum RecordingMode {
    BufferOnly,
    Continuous,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct TimestampedNote {
    pub id: String,
    pub timestamp_sec: f64,
    pub text: String,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct BufferDraftNote {
    pub id: String,
    pub captured_at_sample: u64,
    pub text: String,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct RecordingSession {
    pub id: String,
    pub title: String,
    pub created_at: String,
    pub mode: RecordingMode,
    pub sample_rate: u32,
    pub duration_sec: f64,
    pub trigger_offset_sec: Option<f64>,
    pub audio_file: String,
    pub waveform_peaks: Vec<f32>,
    pub notes: Vec<TimestampedNote>,
}

pub fn validate_session_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 128
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

pub fn session_dir(output_dir: &Path, session_id: &str) -> Result<PathBuf, SessionError> {
    if !validate_session_id(session_id) {
        return Err(SessionError::InvalidSessionId(session_id.to_string()));
    }
    Ok(output_dir.join(session_id))
}

pub fn save_session_metadata(
    output_dir: &Path,
    session: &RecordingSession,
) -> Result<(), SessionError> {
    let dir = session_dir(output_dir, &session.id)?;
    fs::create_dir_all(&dir)?;
    let meta_path = dir.join("session.json");
    let tmp_path = dir.join("session.json.tmp");
    let json = serde_json::to_vec_pretty(session)?;
    {
        let mut f = File::create(&tmp_path)?;
        f.write_all(&json)?;
        f.sync_all()?;
    }
    fs::rename(&tmp_path, &meta_path)?;
    Ok(())
}

pub fn load_session(output_dir: &Path, session_id: &str) -> Result<RecordingSession, SessionError> {
    let dir = session_dir(output_dir, session_id)?;
    let meta_path = dir.join("session.json");
    if !meta_path.exists() {
        return Err(SessionError::NotFound(session_id.to_string()));
    }
    let data = fs::read(meta_path)?;
    let session: RecordingSession = serde_json::from_slice(&data)?;
    Ok(session)
}

pub fn list_sessions(output_dir: &Path) -> Result<Vec<RecordingSession>, SessionError> {
    if !output_dir.exists() {
        return Ok(Vec::new());
    }
    let mut sessions = Vec::new();
    for entry in fs::read_dir(output_dir)? {
        let entry = match entry {
            Ok(e) => e,
            Err(_) => continue,
        };
        let path = entry.path();
        if !path.is_dir() {
            continue;
        }
        let meta_path = path.join("session.json");
        if !meta_path.exists() {
            continue;
        }
        if let Ok(bytes) = fs::read(&meta_path) {
            if let Ok(session) = serde_json::from_slice::<RecordingSession>(&bytes) {
                if validate_session_id(&session.id) {
                    sessions.push(session);
                }
            }
        }
    }
    sessions.sort_by(|a, b| b.created_at.cmp(&a.created_at));
    Ok(sessions)
}

pub fn delete_session(output_dir: &Path, session_id: &str) -> Result<(), SessionError> {
    let dir = session_dir(output_dir, session_id)?;
    if !dir.exists() {
        return Err(SessionError::NotFound(session_id.to_string()));
    }
    fs::remove_dir_all(dir)?;
    Ok(())
}

/// Maps buffer draft notes against the oldest sample index preserved in the saved WAV.
/// Returns `(in_window_notes_sorted, expired_drafts)`.
pub fn map_draft_notes_to_session(
    drafts: &[BufferDraftNote],
    buffer_start_sample: u64,
    sample_rate: u32,
) -> (Vec<TimestampedNote>, Vec<BufferDraftNote>) {
    let sr = sample_rate.max(8_000) as f64;
    let mut mapped = Vec::new();
    let mut expired = Vec::new();

    for d in drafts {
        if d.captured_at_sample >= buffer_start_sample {
            let delta = (d.captured_at_sample - buffer_start_sample) as f64;
            let raw_sec = delta / sr;
            let rounded_sec = (raw_sec * 100.0).round() / 100.0;
            mapped.push(TimestampedNote {
                id: d.id.clone(),
                timestamp_sec: rounded_sec,
                text: d.text.clone(),
                created_at: d.created_at.clone(),
                updated_at: d.created_at.clone(),
            });
        } else {
            expired.push(d.clone());
        }
    }

    mapped.sort_by(|a, b| {
        a.timestamp_sec
            .partial_cmp(&b.timestamp_sec)
            .unwrap_or(std::cmp::Ordering::Equal)
    });

    (mapped, expired)
}

pub fn format_timestamp(seconds: f64) -> String {
    let total_secs = seconds.max(0.0).floor() as u64;
    let hours = total_secs / 3600;
    let mins = (total_secs % 3600) / 60;
    let secs = total_secs % 60;
    if hours > 0 {
        format!("{:02}:{:02}:{:02}", hours, mins, secs)
    } else {
        format!("{:02}:{:02}", mins, secs)
    }
}

pub fn export_notes_markdown(session: &RecordingSession) -> String {
    let mut out = String::new();
    out.push_str(&format!("# {}\n\n", session.title));

    let formatted_date = DateTime::parse_from_rfc3339(&session.created_at)
        .map(|dt| dt.with_timezone(&Local).format("%d/%m/%Y %H:%M").to_string())
        .unwrap_or_else(|_| session.created_at.clone());

    let mode_label = match session.mode {
        RecordingMode::BufferOnly => "Highlight (Buffer)",
        RecordingMode::Continuous => "Buffer + Gravação Contínua",
    };

    out.push_str(&format!("- **Data:** {}\n", formatted_date));
    out.push_str(&format!("- **Modo:** {}\n", mode_label));
    out.push_str(&format!(
        "- **Duração:** {}\n",
        format_timestamp(session.duration_sec)
    ));
    if let Some(offset) = session.trigger_offset_sec {
        out.push_str(&format!(
            "- **Início da gravação contínua:** {}\n",
            format_timestamp(offset)
        ));
    }
    out.push_str(&format!("- **Arquivo de áudio:** `{}`\n\n", session.audio_file));
    out.push_str("## Notas com Timestamp\n\n");

    if session.notes.is_empty() {
        out.push_str("_Nenhuma nota registrada nesta gravação._\n");
    } else {
        let mut sorted = session.notes.clone();
        sorted.sort_by(|a, b| {
            a.timestamp_sec
                .partial_cmp(&b.timestamp_sec)
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        for note in sorted {
            out.push_str(&format!(
                "- **[{}]** {}\n",
                format_timestamp(note.timestamp_sec),
                note.text.replace('\n', "  \n  ")
            ));
        }
    }

    out
}

pub fn generate_session_id() -> String {
    let now = Local::now().format("%Y%m%d_%H%M%S");
    let suffix = &uuid::Uuid::new_v4().simple().to_string()[..6];
    format!("{}_{}", now, suffix)
}

pub fn default_session_title(mode: RecordingMode) -> String {
    let now = Local::now().format("%d/%m %H:%M");
    match mode {
        RecordingMode::BufferOnly => format!("Highlight {}", now),
        RecordingMode::Continuous => format!("Reunião {}", now),
    }
}

pub fn now_iso_utc() -> String {
    Utc::now().to_rfc3339()
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn maps_draft_notes_and_filters_expired_ones() {
        let drafts = vec![
            BufferDraftNote {
                id: "n1".into(),
                captured_at_sample: 500,
                text: "Muito antiga".into(),
                created_at: "2026-01-01T00:00:00Z".into(),
            },
            BufferDraftNote {
                id: "n2".into(),
                captured_at_sample: 48_000 * 3,
                text: "Decisão importante".into(),
                created_at: "2026-01-01T00:01:00Z".into(),
            },
            BufferDraftNote {
                id: "n3".into(),
                captured_at_sample: 48_000 * 10,
                text: "Prazo sexta".into(),
                created_at: "2026-01-01T00:02:00Z".into(),
            },
        ];

        let (mapped, expired) = map_draft_notes_to_session(&drafts, 48_000, 48_000);
        assert_eq!(expired.len(), 1);
        assert_eq!(expired[0].id, "n1");
        assert_eq!(mapped.len(), 2);
        assert!((mapped[0].timestamp_sec - 2.0).abs() < 1e-6);
        assert!((mapped[1].timestamp_sec - 9.0).abs() < 1e-6);
    }

    #[test]
    fn crud_session_and_rejects_traversal() {
        assert!(!validate_session_id("../evil"));
        assert!(!validate_session_id("a/b"));
        assert!(validate_session_id("20261214_120000_ab12cd"));

        let dir = tempdir().unwrap();
        let session = RecordingSession {
            id: "20261214_120000_ab12cd".into(),
            title: "Alinhamento Produto".into(),
            created_at: "2026-12-14T12:00:00Z".into(),
            mode: RecordingMode::Continuous,
            sample_rate: 48_000,
            duration_sec: 125.0,
            trigger_offset_sec: Some(60.0),
            audio_file: "audio.wav".into(),
            waveform_peaks: vec![0.1, 0.5, 0.8],
            notes: vec![TimestampedNote {
                id: "note1".into(),
                timestamp_sec: 72.0,
                text: "Definido escopo v1".into(),
                created_at: "2026-12-14T12:01:12Z".into(),
                updated_at: "2026-12-14T12:01:12Z".into(),
            }],
        };

        save_session_metadata(dir.path(), &session).unwrap();
        let loaded = load_session(dir.path(), &session.id).unwrap();
        assert_eq!(loaded, session);

        let md = export_notes_markdown(&loaded);
        assert!(md.contains("[01:12]"));
        assert!(md.contains("Definido escopo v1"));

        let list = list_sessions(dir.path()).unwrap();
        assert_eq!(list.len(), 1);

        delete_session(dir.path(), &session.id).unwrap();
        assert!(list_sessions(dir.path()).unwrap().is_empty());
    }
}
