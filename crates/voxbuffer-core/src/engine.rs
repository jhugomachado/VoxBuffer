use std::collections::VecDeque;
use std::fs;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::thread;

use crossbeam_channel::{bounded, Sender};
use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::config::AppSettings;
use crate::dsp::MeterReadings;
use crate::ring_buffer::AudioRingBuffer;
use crate::session::{
    default_session_title, generate_session_id, map_draft_notes_to_session, now_iso_utc,
    save_session_metadata, BufferDraftNote, RecordingMode, RecordingSession, SessionError,
    TimestampedNote,
};
use crate::wav_stream::StreamingWavWriter;

const LIVE_PEAK_HISTORY_LEN: usize = 120;

#[derive(Debug, Error)]
pub enum EngineError {
    #[error("Já existe uma gravação contínua em andamento")]
    AlreadyContinuous,
    #[error("Nenhuma gravação contínua em andamento")]
    NotContinuous,
    #[error("Não há áudio suficiente no buffer ainda")]
    BufferEmpty,
    #[error("Nota não encontrada: {0}")]
    NoteNotFound(String),
    #[error("Erro de sessão: {0}")]
    Session(#[from] SessionError),
    #[error("Erro de E/S ao gravar WAV: {0}")]
    Io(#[from] std::io::Error),
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum EngineStateKind {
    Paused,
    Buffering,
    ContinuousRecording,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct DraftNoteStatus {
    pub id: String,
    pub text: String,
    pub created_at: String,
    pub captured_at_sample: u64,
    pub offset_from_buffer_start_sec: f64,
    pub age_sec: f64,
    pub in_buffer: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EngineSnapshot {
    pub state: EngineStateKind,
    pub sample_rate: u32,
    pub buffer_capacity_sec: f64,
    pub buffer_filled_sec: f64,
    pub continuous_elapsed_sec: f64,
    pub total_samples_written: u64,
    pub active_session: Option<RecordingSession>,
    pub draft_notes: Vec<DraftNoteStatus>,
    pub live_peaks: Vec<f32>,
    pub meter: MeterReadings,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TelemetryPayload {
    pub state: EngineStateKind,
    pub sample_rate: u32,
    pub buffer_capacity_sec: f64,
    pub buffer_filled_sec: f64,
    pub continuous_elapsed_sec: f64,
    pub total_samples_written: u64,
    pub meter: MeterReadings,
    pub live_peaks: Vec<f32>,
    pub mic_error: Option<String>,
    pub active_device_name: Option<String>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ActionKind {
    BufferSaved,
    ContinuousStarted,
    ContinuousStopped,
    MicPaused,
    MicResumed,
    Error,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ActionFeedback {
    pub kind: ActionKind,
    pub message: String,
    pub session_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LiveAnchor {
    pub captured_at_sample: u64,
    pub continuous_elapsed_sec: Option<f64>,
    pub state: EngineStateKind,
}

struct ActiveContinuous {
    session: RecordingSession,
    writer: StreamingWavWriter,
    trigger_sample: u64,
    output_dir: PathBuf,
}

enum InternalState {
    Paused,
    Buffering,
    Continuous(ActiveContinuous),
}

struct EngineCore {
    state: InternalState,
    ring_buffer: AudioRingBuffer,
    sample_rate: u32,
    buffer_minutes: u32,
    output_dir: PathBuf,
    draft_notes: Vec<BufferDraftNote>,
    live_peaks: VecDeque<f32>,
    peak_window_max: f32,
    peak_window_samples: usize,
    peak_sample_acc: usize,
    last_meter: MeterReadings,
}

impl EngineCore {
    fn state_kind(&self) -> EngineStateKind {
        match &self.state {
            InternalState::Paused => EngineStateKind::Paused,
            InternalState::Buffering => EngineStateKind::Buffering,
            InternalState::Continuous(_) => EngineStateKind::ContinuousRecording,
        }
    }

    fn buffer_capacity_sec(&self) -> f64 {
        (self.buffer_minutes as f64) * 60.0
    }

    fn buffer_filled_sec(&self) -> f64 {
        (self.ring_buffer.len() as f64) / (self.sample_rate.max(8_000) as f64)
    }

    fn continuous_elapsed_sec(&self) -> f64 {
        match &self.state {
            InternalState::Continuous(active) => {
                let written = self.ring_buffer.total_samples_written();
                let post_trigger = written.saturating_sub(active.trigger_sample);
                (post_trigger as f64) / (self.sample_rate.max(8_000) as f64)
            }
            _ => 0.0,
        }
    }

    fn compute_draft_note_statuses(&self) -> Vec<DraftNoteStatus> {
        let start_sample = self.ring_buffer.start_sample_index();
        let total = self.ring_buffer.total_samples_written();
        let sr = self.sample_rate.max(8_000) as f64;

        self.draft_notes
            .iter()
            .map(|d| {
                let in_buffer = d.captured_at_sample >= start_sample;
                let offset = if in_buffer {
                    (d.captured_at_sample - start_sample) as f64 / sr
                } else {
                    0.0
                };
                let age_sec = total.saturating_sub(d.captured_at_sample) as f64 / sr;
                DraftNoteStatus {
                    id: d.id.clone(),
                    text: d.text.clone(),
                    created_at: d.created_at.clone(),
                    captured_at_sample: d.captured_at_sample,
                    offset_from_buffer_start_sec: (offset * 100.0).round() / 100.0,
                    age_sec: (age_sec * 100.0).round() / 100.0,
                    in_buffer,
                }
            })
            .collect()
    }

    fn push_live_peaks(&mut self, samples: &[i16]) {
        for &s in samples {
            let amp = (s.saturating_abs() as f32) / 32768.0;
            if amp > self.peak_window_max {
                self.peak_window_max = amp;
            }
            self.peak_sample_acc += 1;
            if self.peak_sample_acc >= self.peak_window_samples {
                if self.live_peaks.len() >= LIVE_PEAK_HISTORY_LEN {
                    self.live_peaks.pop_front();
                }
                self.live_peaks.push_back(self.peak_window_max.clamp(0.0, 1.0));
                self.peak_window_max = 0.0;
                self.peak_sample_acc = 0;
            }
        }
    }
}

pub struct AudioChunkMsg {
    pub samples: Vec<i16>,
    pub meter: MeterReadings,
}

#[derive(Clone)]
pub struct RecorderEngine {
    core: Arc<Mutex<EngineCore>>,
    op_lock: Arc<Mutex<()>>,
    audio_tx: Sender<AudioChunkMsg>,
}

impl RecorderEngine {
    pub fn new(settings: &AppSettings, initial_sample_rate: u32) -> Self {
        let sr = initial_sample_rate.max(8_000);
        let cap_samples = (settings.buffer_minutes.clamp(1, 60) as usize) * 60 * (sr as usize);
        let peak_window_samples = (sr as usize / 20).max(1); // ~50 ms bars for 20 Hz UI

        let core = Arc::new(Mutex::new(EngineCore {
            state: InternalState::Buffering,
            ring_buffer: AudioRingBuffer::new(cap_samples),
            sample_rate: sr,
            buffer_minutes: settings.buffer_minutes.clamp(1, 60),
            output_dir: settings.output_dir.clone(),
            draft_notes: Vec::new(),
            live_peaks: VecDeque::with_capacity(LIVE_PEAK_HISTORY_LEN),
            peak_window_max: 0.0,
            peak_window_samples,
            peak_sample_acc: 0,
            last_meter: MeterReadings {
                rms_db: -60.0,
                peak_db: -60.0,
                ..Default::default()
            },
        }));

        let (audio_tx, audio_rx) = bounded::<AudioChunkMsg>(256);
        let worker_core = Arc::clone(&core);

        thread::Builder::new()
            .name("voxbuffer-engine-worker".into())
            .spawn(move || {
                while let Ok(msg) = audio_rx.recv() {
                    Self::ingest_chunk(&worker_core, &msg.samples, msg.meter);
                }
            })
            .expect("failed to spawn voxbuffer engine worker thread");

        Self {
            core,
            op_lock: Arc::new(Mutex::new(())),
            audio_tx,
        }
    }

    /// Non-blocking sender used by the real-time WASAPI/cpal callback.
    pub fn audio_sender(&self) -> Sender<AudioChunkMsg> {
        self.audio_tx.clone()
    }

    /// Deterministic synchronous ingestion helper (also ideal for integration tests).
    pub fn process_pcm_chunk(&self, samples: &[i16], meter: MeterReadings) {
        Self::ingest_chunk(&self.core, samples, meter);
    }

    fn ingest_chunk(core_arc: &Arc<Mutex<EngineCore>>, samples: &[i16], meter: MeterReadings) {
        let mut core = core_arc.lock().unwrap();
        core.last_meter = meter;

        if matches!(core.state, InternalState::Paused) {
            return;
        }

        if !samples.is_empty() {
            core.ring_buffer.push_slice(samples);
            core.push_live_peaks(samples);

            if let InternalState::Continuous(ref mut active) = core.state {
                let _ = active.writer.write_samples(samples);
                active.session.duration_sec = active.writer.duration_sec();
            }
        }
    }

    pub fn reconfigure_sample_rate(&self, new_sample_rate: u32) {
        let _op = self.op_lock.lock().unwrap();
        let mut core = self.core.lock().unwrap();
        let sr = new_sample_rate.max(8_000);
        if sr == core.sample_rate {
            return;
        }
        // Only reset ring buffer when not writing an active WAV stream.
        if !matches!(core.state, InternalState::Continuous(_)) {
            core.sample_rate = sr;
            let new_cap = (core.buffer_minutes as usize) * 60 * (sr as usize);
            core.ring_buffer.clear();
            core.ring_buffer.resize(new_cap);
            core.peak_window_samples = (sr as usize / 20).max(1);
            core.peak_sample_acc = 0;
            core.peak_window_max = 0.0;
        }
    }

    pub fn apply_settings(&self, settings: &AppSettings) {
        let _op = self.op_lock.lock().unwrap();
        let mut core = self.core.lock().unwrap();
        let new_minutes = settings.buffer_minutes.clamp(1, 60);
        core.output_dir = settings.output_dir.clone();
        if new_minutes != core.buffer_minutes {
            core.buffer_minutes = new_minutes;
            let new_cap = (new_minutes as usize) * 60 * (core.sample_rate as usize);
            core.ring_buffer.resize(new_cap);
        }
    }

    pub fn set_paused(&self, paused: bool) -> Result<EngineStateKind, EngineError> {
        let _op = self.op_lock.lock().unwrap();
        let mut core = self.core.lock().unwrap();
        match (&core.state, paused) {
            (InternalState::Continuous(_), true) => {
                // Keep continuous recording intact; caller should stop recording first.
                return Err(EngineError::AlreadyContinuous);
            }
            (InternalState::Buffering, true) => {
                core.state = InternalState::Paused;
            }
            (InternalState::Paused, false) => {
                core.state = InternalState::Buffering;
            }
            _ => {}
        }
        Ok(core.state_kind())
    }

    pub fn toggle_pause(&self) -> Result<EngineStateKind, EngineError> {
        let is_paused = {
            let core = self.core.lock().unwrap();
            matches!(core.state, InternalState::Paused)
        };
        self.set_paused(!is_paused)
    }

    pub fn capture_live_anchor(&self) -> LiveAnchor {
        let core = self.core.lock().unwrap();
        let continuous_elapsed_sec = match &core.state {
            InternalState::Continuous(active) => Some(active.writer.duration_sec()),
            _ => None,
        };
        LiveAnchor {
            captured_at_sample: core.ring_buffer.total_samples_written(),
            continuous_elapsed_sec,
            state: core.state_kind(),
        }
    }

    pub fn add_live_note(
        &self,
        text: String,
        anchor_sample: Option<u64>,
        target_elapsed_sec: Option<f64>,
    ) -> Result<EngineSnapshot, EngineError> {
        let clean = text.trim().to_string();
        if clean.is_empty() {
            return Ok(self.snapshot());
        }

        let mut core = self.core.lock().unwrap();
        let now = now_iso_utc();
        let id = uuid::Uuid::new_v4().to_string();

        match &mut core.state {
            InternalState::Continuous(active) => {
                let max_sec = active.writer.duration_sec();
                let ts = target_elapsed_sec
                    .unwrap_or(max_sec)
                    .clamp(0.0, max_sec.max(0.0));
                let rounded = (ts * 100.0).round() / 100.0;
                active.session.notes.push(TimestampedNote {
                    id,
                    timestamp_sec: rounded,
                    text: clean,
                    created_at: now.clone(),
                    updated_at: now,
                });
                active.session.notes.sort_by(|a, b| {
                    a.timestamp_sec
                        .partial_cmp(&b.timestamp_sec)
                        .unwrap_or(std::cmp::Ordering::Equal)
                });
                save_session_metadata(&active.output_dir, &active.session)?;
            }
            InternalState::Buffering | InternalState::Paused => {
                let total = core.ring_buffer.total_samples_written();
                let captured = anchor_sample.unwrap_or(total).min(total);
                core.draft_notes.push(BufferDraftNote {
                    id,
                    captured_at_sample: captured,
                    text: clean,
                    created_at: now,
                });
            }
        }

        drop(core);
        Ok(self.snapshot())
    }

    pub fn update_live_note(
        &self,
        note_id: &str,
        new_text: String,
    ) -> Result<EngineSnapshot, EngineError> {
        let clean = new_text.trim().to_string();
        let mut core = self.core.lock().unwrap();

        match &mut core.state {
            InternalState::Continuous(active) => {
                let note = active
                    .session
                    .notes
                    .iter_mut()
                    .find(|n| n.id == note_id)
                    .ok_or_else(|| EngineError::NoteNotFound(note_id.to_string()))?;
                note.text = clean;
                note.updated_at = now_iso_utc();
                save_session_metadata(&active.output_dir, &active.session)?;
            }
            InternalState::Buffering | InternalState::Paused => {
                let note = core
                    .draft_notes
                    .iter_mut()
                    .find(|n| n.id == note_id)
                    .ok_or_else(|| EngineError::NoteNotFound(note_id.to_string()))?;
                note.text = clean;
            }
        }

        drop(core);
        Ok(self.snapshot())
    }

    pub fn delete_live_note(&self, note_id: &str) -> Result<EngineSnapshot, EngineError> {
        let mut core = self.core.lock().unwrap();
        match &mut core.state {
            InternalState::Continuous(active) => {
                let prev = active.session.notes.len();
                active.session.notes.retain(|n| n.id != note_id);
                if active.session.notes.len() == prev {
                    return Err(EngineError::NoteNotFound(note_id.to_string()));
                }
                save_session_metadata(&active.output_dir, &active.session)?;
            }
            InternalState::Buffering | InternalState::Paused => {
                let prev = core.draft_notes.len();
                core.draft_notes.retain(|n| n.id != note_id);
                if core.draft_notes.len() == prev {
                    return Err(EngineError::NoteNotFound(note_id.to_string()));
                }
            }
        }
        drop(core);
        Ok(self.snapshot())
    }

    /// Action 1: Save ONLY the last X minutes currently in the ring buffer as a standalone WAV + JSON session.
    /// Can be called during Buffering (or even during ContinuousRecording without interrupting it).
    pub fn save_buffer_only(&self) -> Result<RecordingSession, EngineError> {
        let _op = self.op_lock.lock().unwrap();

        let (samples, start_sample, sample_rate, output_dir, notes) = {
            let core = self.core.lock().unwrap();
            let (samples, start_sample) = core.ring_buffer.snapshot();
            if samples.is_empty() {
                return Err(EngineError::BufferEmpty);
            }
            let sr = core.sample_rate;
            let mapped = match &core.state {
                InternalState::Continuous(active) => {
                    // Map notes from active session that fall within the ring buffer window.
                    let window_dur = (samples.len() as f64) / (sr.max(8_000) as f64);
                    let active_dur = active.session.duration_sec;
                    let window_start_in_active = (active_dur - window_dur).max(0.0);
                    active
                        .session
                        .notes
                        .iter()
                        .filter(|n| n.timestamp_sec >= window_start_in_active)
                        .map(|n| {
                            let mut cloned = n.clone();
                            cloned.timestamp_sec =
                                ((n.timestamp_sec - window_start_in_active) * 100.0).round() / 100.0;
                            cloned
                        })
                        .collect()
                }
                _ => {
                    let (mapped, _) = map_draft_notes_to_session(&core.draft_notes, start_sample, sr);
                    mapped
                }
            };
            (samples, start_sample, sr, core.output_dir.clone(), mapped)
        };

        let _ = start_sample;
        let session_id = generate_session_id();
        let dir = output_dir.join(&session_id);
        fs::create_dir_all(&dir)?;

        let wav_path = dir.join("audio.wav");
        let mut writer = StreamingWavWriter::create(&wav_path, sample_rate)?;
        writer.write_samples(&samples)?;
        let summary = writer.finalize()?;

        let session = RecordingSession {
            id: session_id,
            title: default_session_title(RecordingMode::BufferOnly),
            created_at: now_iso_utc(),
            mode: RecordingMode::BufferOnly,
            sample_rate,
            duration_sec: summary.duration_sec,
            trigger_offset_sec: None,
            audio_file: "audio.wav".to_string(),
            waveform_peaks: summary.peaks,
            notes,
        };
        save_session_metadata(&output_dir, &session)?;
        Ok(session)
    }

    /// Action 2 (Start): Flush the current ring buffer to a new WAV file and seamlessly continue
    /// appending live audio to the exact same recording until `stop_continuous()` is called.
    pub fn start_continuous_from_buffer(&self) -> Result<RecordingSession, EngineError> {
        let _op = self.op_lock.lock().unwrap();

        let (samples, start_sample, snapshot_end_sample, sample_rate, output_dir, mapped_notes) = {
            let core = self.core.lock().unwrap();
            if matches!(core.state, InternalState::Continuous(_)) {
                return Err(EngineError::AlreadyContinuous);
            }
            let (samples, start_sample) = core.ring_buffer.snapshot();
            let snapshot_end_sample = start_sample + (samples.len() as u64);
            let sr = core.sample_rate;
            let (mapped_notes, _) = map_draft_notes_to_session(&core.draft_notes, start_sample, sr);
            (
                samples,
                start_sample,
                snapshot_end_sample,
                sr,
                core.output_dir.clone(),
                mapped_notes,
            )
        };

        let _ = start_sample;
        let session_id = generate_session_id();
        let dir = output_dir.join(&session_id);
        fs::create_dir_all(&dir)?;

        let wav_path = dir.join("audio.wav");
        let mut writer = StreamingWavWriter::create(&wav_path, sample_rate)?;
        if !samples.is_empty() {
            writer.write_samples(&samples)?;
        }
        let trigger_offset_sec =
            ((samples.len() as f64) / (sample_rate.max(8_000) as f64) * 100.0).round() / 100.0;

        let mut core = self.core.lock().unwrap();
        if matches!(core.state, InternalState::Continuous(_)) {
            return Err(EngineError::AlreadyContinuous);
        }

        // Write any samples that arrived while we were creating the initial WAV file on disk.
        let current_total = core.ring_buffer.total_samples_written();
        let catchup_len = current_total.saturating_sub(snapshot_end_sample) as usize;
        if catchup_len > 0 {
            let (latest, _) = core.ring_buffer.snapshot();
            let take = catchup_len.min(latest.len());
            if take > 0 {
                writer.write_samples(&latest[latest.len() - take..])?;
            }
        }
        writer.sync_header()?;

        let session = RecordingSession {
            id: session_id,
            title: default_session_title(RecordingMode::Continuous),
            created_at: now_iso_utc(),
            mode: RecordingMode::Continuous,
            sample_rate,
            duration_sec: writer.duration_sec(),
            trigger_offset_sec: Some(trigger_offset_sec),
            audio_file: "audio.wav".to_string(),
            waveform_peaks: Vec::new(),
            notes: mapped_notes,
        };

        save_session_metadata(&output_dir, &session)?;
        core.draft_notes.clear();
        core.state = InternalState::Continuous(ActiveContinuous {
            session: session.clone(),
            writer,
            trigger_sample: snapshot_end_sample,
            output_dir,
        });

        Ok(session)
    }

    /// Action 2 (Stop): Finalizes the active continuous recording WAV header, computes waveform peaks,
    /// saves `session.json`, and returns to `Buffering` mode.
    pub fn stop_continuous(&self) -> Result<RecordingSession, EngineError> {
        let _op = self.op_lock.lock().unwrap();

        let active = {
            let mut core = self.core.lock().unwrap();
            let prev = std::mem::replace(&mut core.state, InternalState::Buffering);
            match prev {
                InternalState::Continuous(active) => active,
                other => {
                    core.state = other;
                    return Err(EngineError::NotContinuous);
                }
            }
        };

        let mut session = active.session;
        let summary = active.writer.finalize()?;
        session.duration_sec = summary.duration_sec;
        session.waveform_peaks = summary.peaks;

        save_session_metadata(&active.output_dir, &session)?;
        Ok(session)
    }

    pub fn snapshot(&self) -> EngineSnapshot {
        let core = self.core.lock().unwrap();
        let active_session = match &core.state {
            InternalState::Continuous(active) => Some(active.session.clone()),
            _ => None,
        };
        let draft_notes = match &core.state {
            InternalState::Continuous(_) => Vec::new(),
            _ => core.compute_draft_note_statuses(),
        };

        EngineSnapshot {
            state: core.state_kind(),
            sample_rate: core.sample_rate,
            buffer_capacity_sec: core.buffer_capacity_sec(),
            buffer_filled_sec: core.buffer_filled_sec(),
            continuous_elapsed_sec: core.continuous_elapsed_sec(),
            total_samples_written: core.ring_buffer.total_samples_written(),
            active_session,
            draft_notes,
            live_peaks: core.live_peaks.iter().copied().collect(),
            meter: core.last_meter,
        }
    }

    pub fn telemetry(
        &self,
        mic_error: Option<String>,
        active_device_name: Option<String>,
    ) -> TelemetryPayload {
        let core = self.core.lock().unwrap();
        TelemetryPayload {
            state: core.state_kind(),
            sample_rate: core.sample_rate,
            buffer_capacity_sec: core.buffer_capacity_sec(),
            buffer_filled_sec: core.buffer_filled_sec(),
            continuous_elapsed_sec: core.continuous_elapsed_sec(),
            total_samples_written: core.ring_buffer.total_samples_written(),
            meter: core.last_meter,
            live_peaks: core.live_peaks.iter().copied().collect(),
            mic_error,
            active_device_name,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::session::load_session;
    use tempfile::tempdir;

    #[test]
    fn full_workflow_buffering_highlight_and_continuous_with_notes() {
        let dir = tempdir().unwrap();
        let mut settings = AppSettings::with_default_output_dir(dir.path().to_path_buf());
        settings.buffer_minutes = 1; // 60s buffer at 8000 Hz = 480_000 samples

        let sr = 8_000_u32;
        let engine = RecorderEngine::new(&settings, sr);
        let meter = MeterReadings::default();

        // 1. Push 4 seconds of audio while buffering, add a note at 2s
        let two_sec: Vec<i16> = (0..16_000).map(|i| ((i % 40) as i16) * 100).collect();
        engine.process_pcm_chunk(&two_sec, meter);
        engine
            .add_live_note("Ponto A no buffer".into(), None, None)
            .unwrap();
        engine.process_pcm_chunk(&two_sec, meter);

        // 2. Save Buffer Only -> expect 4s WAV with note at ~2.0s
        let highlight = engine.save_buffer_only().unwrap();
        assert_eq!(highlight.mode, RecordingMode::BufferOnly);
        assert!((highlight.duration_sec - 4.0).abs() < 1e-6);
        assert_eq!(highlight.notes.len(), 1);
        assert!((highlight.notes[0].timestamp_sec - 2.0).abs() < 1e-6);

        let wav_path = dir.path().join(&highlight.id).join("audio.wav");
        let reader = hound::WavReader::open(wav_path).unwrap();
        assert_eq!(reader.len(), 32_000);

        // 3. Start Continuous from Buffer (contains the 4s buffer + note at 2.0s)
        let active = engine.start_continuous_from_buffer().unwrap();
        assert_eq!(active.mode, RecordingMode::Continuous);
        assert_eq!(active.trigger_offset_sec, Some(4.0));
        assert_eq!(active.notes.len(), 1);

        // 4. Record 3 more seconds continuously and add a live note at 7.0s
        let three_sec: Vec<i16> = (0..24_000).map(|i| -((i % 50) as i16) * 90).collect();
        engine.process_pcm_chunk(&three_sec, meter);
        engine
            .add_live_note("Decisão contínua".into(), None, None)
            .unwrap();

        let snap = engine.snapshot();
        assert_eq!(snap.state, EngineStateKind::ContinuousRecording);
        assert!((snap.continuous_elapsed_sec - 3.0).abs() < 1e-6);

        // 5. Stop Continuous -> expect 7.0s WAV, trigger_offset 4.0s, 2 notes at ~2s & ~7s
        let finished = engine.stop_continuous().unwrap();
        assert!((finished.duration_sec - 7.0).abs() < 1e-6);
        assert_eq!(finished.notes.len(), 2);
        assert!((finished.notes[0].timestamp_sec - 2.0).abs() < 1e-6);
        assert!((finished.notes[1].timestamp_sec - 7.0).abs() < 1e-6);
        assert!(!finished.waveform_peaks.is_empty());

        let reloaded = load_session(dir.path(), &finished.id).unwrap();
        assert_eq!(reloaded.notes.len(), 2);

        let cont_wav = dir.path().join(&finished.id).join("audio.wav");
        let cont_reader = hound::WavReader::open(cont_wav).unwrap();
        assert_eq!(cont_reader.len(), 56_000);
    }
}
