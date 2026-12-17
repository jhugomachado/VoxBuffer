use std::collections::VecDeque;
use std::fs;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::thread;

use crossbeam_channel::{bounded, Sender};
use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::config::{AppSettings, AudioFormat};
use crate::dsp::MeterReadings;
use crate::mp3_export::{encode_mono_pcm_to_mp3, transcode_wav_to_mp3};
use crate::ring_buffer::AudioRingBuffer;
use crate::session::{
    format_timestamp, generate_session_id, now_iso_utc, save_highlight_metadata,
    save_session_metadata, unique_highlight_path, unique_meeting_path, BufferDraftNote,
    RecordingMode, RecordingSession, SessionError, TimestampedNote,
};
use crate::wav_stream::{downsample_peaks, PeakAccumulator, StreamingWavWriter};

const BUCKETS_PER_SECOND: usize = 4;
const BUFFER_WAVEFORM_BARS: usize = 420;

#[derive(Debug, Error)]
pub enum EngineError {
    #[error("Já existe uma reunião sendo gravada")]
    AlreadyContinuous,
    #[error("Nenhuma reunião sendo gravada no momento")]
    NotContinuous,
    #[error("Ainda não há áudio gravado para salvar")]
    BufferEmpty,
    #[error("Anotação não encontrada: {0}")]
    NoteNotFound(String),
    #[error("Erro ao salvar gravação: {0}")]
    Session(#[from] SessionError),
    #[error("Erro ao gravar arquivo de áudio: {0}")]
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
    #[serde(default)]
    pub file_path: Option<String>,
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
    wav_path: PathBuf,
    audio_format: AudioFormat,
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
    audio_format: AudioFormat,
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

    fn buffer_peak_capacity(&self) -> usize {
        (self.buffer_minutes.clamp(1, 60) as usize) * 60 * BUCKETS_PER_SECOND
    }

    fn clear_buffer_peaks(&mut self) {
        self.live_peaks.clear();
        self.peak_window_max = 0.0;
        self.peak_sample_acc = 0;
    }

    fn trim_buffer_peaks(&mut self) {
        let cap = self.buffer_peak_capacity();
        while self.live_peaks.len() > cap {
            self.live_peaks.pop_front();
        }
    }

    fn push_live_peaks(&mut self, samples: &[i16]) {
        let cap = self.buffer_peak_capacity().max(1);
        for &s in samples {
            let amp = (s.saturating_abs() as f32) / 32768.0;
            if amp > self.peak_window_max {
                self.peak_window_max = amp;
            }
            self.peak_sample_acc += 1;
            if self.peak_sample_acc >= self.peak_window_samples {
                while self.live_peaks.len() >= cap {
                    self.live_peaks.pop_front();
                }
                self.live_peaks.push_back(self.peak_window_max.clamp(0.0, 1.0));
                self.peak_window_max = 0.0;
                self.peak_sample_acc = 0;
            }
        }
    }

    /// Projects the entire ring-buffer peak history onto `BUFFER_WAVEFORM_BARS` exact timeline slots.
    /// When the buffer is partially filled, returns only the filled prefix of bars (left-to-right);
    /// once full, returns all `BUFFER_WAVEFORM_BARS` bars sliding left as old audio expires.
    fn buffer_waveform_bars(&self) -> Vec<f32> {
        let cap = self.buffer_peak_capacity().max(1);
        let stored_len = self.live_peaks.len().min(cap);
        let has_partial = self.peak_sample_acc > 0;
        let total_buckets = if has_partial && stored_len < cap {
            stored_len + 1
        } else {
            stored_len
        };
        if total_buckets == 0 {
            return Vec::new();
        }

        let bucket_at = |idx: usize| -> f32 {
            if idx < stored_len {
                let v = self.live_peaks[idx];
                if has_partial && stored_len == cap && idx == stored_len - 1 {
                    v.max(self.peak_window_max.clamp(0.0, 1.0))
                } else {
                    v
                }
            } else {
                self.peak_window_max.clamp(0.0, 1.0)
            }
        };

        let mut bars = Vec::with_capacity(BUFFER_WAVEFORM_BARS);
        for i in 0..BUFFER_WAVEFORM_BARS {
            let start = (i * cap) / BUFFER_WAVEFORM_BARS;
            if start >= total_buckets {
                break;
            }
            let end = (((i + 1) * cap) / BUFFER_WAVEFORM_BARS)
                .max(start + 1)
                .min(total_buckets);
            let mut max_amp = 0.0_f32;
            for b in start..end {
                let a = bucket_at(b);
                if a > max_amp {
                    max_amp = a;
                }
            }
            bars.push(max_amp);
        }
        bars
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
        let buf_min = settings.buffer_minutes.clamp(1, 60);
        let cap_samples = (buf_min as usize) * 60 * (sr as usize);
        let peak_window_samples = (sr as usize / BUCKETS_PER_SECOND).max(1);
        let peak_cap = (buf_min as usize) * 60 * BUCKETS_PER_SECOND;

        let core = Arc::new(Mutex::new(EngineCore {
            state: InternalState::Buffering,
            ring_buffer: AudioRingBuffer::new(cap_samples),
            sample_rate: sr,
            buffer_minutes: buf_min,
            audio_format: settings.audio_format,
            output_dir: settings.output_dir.clone(),
            draft_notes: Vec::new(),
            live_peaks: VecDeque::with_capacity(peak_cap.min(7200)),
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

    pub fn audio_sender(&self) -> Sender<AudioChunkMsg> {
        self.audio_tx.clone()
    }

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
        if !matches!(core.state, InternalState::Continuous(_)) {
            core.sample_rate = sr;
            let new_cap = (core.buffer_minutes as usize) * 60 * (sr as usize);
            core.ring_buffer.clear();
            core.ring_buffer.resize(new_cap);
            core.peak_window_samples = (sr as usize / BUCKETS_PER_SECOND).max(1);
            core.clear_buffer_peaks();
        }
    }

    pub fn apply_settings(&self, settings: &AppSettings) {
        let _op = self.op_lock.lock().unwrap();
        let mut core = self.core.lock().unwrap();
        let new_minutes = settings.buffer_minutes.clamp(1, 60);
        core.output_dir = settings.output_dir.clone();
        core.audio_format = settings.audio_format;
        if new_minutes != core.buffer_minutes {
            core.buffer_minutes = new_minutes;
            let new_cap = (new_minutes as usize) * 60 * (core.sample_rate as usize);
            core.ring_buffer.resize(new_cap);
            core.trim_buffer_peaks();
        }
    }

    pub fn set_paused(&self, paused: bool) -> Result<EngineStateKind, EngineError> {
        let _op = self.op_lock.lock().unwrap();
        let mut core = self.core.lock().unwrap();
        match (&core.state, paused) {
            (InternalState::Continuous(_), true) => {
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

    pub fn rename_active_session(&self, title: String) -> Result<EngineSnapshot, EngineError> {
        let clean = title.trim().to_string();
        if clean.is_empty() {
            return Ok(self.snapshot());
        }
        let mut core = self.core.lock().unwrap();
        if let InternalState::Continuous(ref mut active) = core.state {
            active.session.title = clean;
            save_session_metadata(&active.output_dir, &active.session)?;
        }
        drop(core);
        Ok(self.snapshot())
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
                    is_marker: false,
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

    /// Action 1 ("Salvar Highlight"): Saves the buffered audio directly as
    /// `<output_dir>/VoxBuffer Highlight DD-MM-YYYY HHhMMmSSs.mp3` (or `.wav`) and IMMEDIATELY
    /// clears the ring buffer so a brand-new buffer starts at 00:00 with zero overlap.
    pub fn save_buffer_only(&self) -> Result<RecordingSession, EngineError> {
        let _op = self.op_lock.lock().unwrap();

        let (samples, sample_rate, output_dir, audio_format) = {
            let mut core = self.core.lock().unwrap();
            let (samples, _) = core.ring_buffer.snapshot();
            if samples.is_empty() {
                return Err(EngineError::BufferEmpty);
            }
            let sr = core.sample_rate;
            let out_dir = core.output_dir.clone();
            let fmt = core.audio_format;
            core.ring_buffer.clear();
            core.clear_buffer_peaks();
            core.draft_notes.clear();
            (samples, sr, out_dir, fmt)
        };

        fs::create_dir_all(&output_dir)?;
        let ext = match audio_format {
            AudioFormat::Mp3 => "mp3",
            AudioFormat::Wav => "wav",
        };
        let out_path = unique_highlight_path(&output_dir, ext);
        let file_name = out_path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("VoxBuffer Highlight.mp3")
            .to_string();
        let title = out_path
            .file_stem()
            .and_then(|n| n.to_str())
            .unwrap_or("VoxBuffer Highlight")
            .to_string();

        let (duration_sec, peaks) = match audio_format {
            AudioFormat::Mp3 => {
                encode_mono_pcm_to_mp3(&samples, sample_rate, &out_path)?;
                let mut acc = PeakAccumulator::new(sample_rate);
                acc.push_samples(&samples);
                let peaks = downsample_peaks(&acc.finish(), 1500);
                let dur = (samples.len() as f64) / (sample_rate.max(8_000) as f64);
                (dur, peaks)
            }
            AudioFormat::Wav => {
                let mut writer = StreamingWavWriter::create(&out_path, sample_rate)?;
                writer.write_samples(&samples)?;
                let summary = writer.finalize()?;
                (summary.duration_sec, summary.peaks)
            }
        };

        let session = RecordingSession {
            id: format!("hl_{}", generate_session_id()),
            title,
            created_at: now_iso_utc(),
            mode: RecordingMode::BufferOnly,
            sample_rate,
            duration_sec,
            trigger_offset_sec: None,
            audio_file: file_name,
            saved_path: Some(out_path.to_string_lossy().to_string()),
            waveform_peaks: peaks,
            notes: Vec::new(),
        };
        save_highlight_metadata(&output_dir, &session)?;
        Ok(session)
    }

    /// Action 2 ("Modo Reunião"): Exploits the existing ring buffer, keeps recording
    /// forward seamlessly, and adds an automatic marker note at `trigger_offset_sec`
    /// indicating exactly where Modo Reunião started.
    pub fn start_continuous_from_buffer(&self) -> Result<RecordingSession, EngineError> {
        let _op = self.op_lock.lock().unwrap();

        let (samples, snapshot_end_sample, sample_rate, output_dir, audio_format) = {
            let core = self.core.lock().unwrap();
            if matches!(core.state, InternalState::Continuous(_)) {
                return Err(EngineError::AlreadyContinuous);
            }
            let (samples, start_sample) = core.ring_buffer.snapshot();
            let snapshot_end_sample = start_sample + (samples.len() as u64);
            (
                samples,
                snapshot_end_sample,
                core.sample_rate,
                core.output_dir.clone(),
                core.audio_format,
            )
        };

        fs::create_dir_all(&output_dir)?;
        let session_id = format!("reuniao_{}", generate_session_id());
        let wav_path = unique_meeting_path(&output_dir, "wav");
        let wav_file_name = wav_path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("VoxBuffer Reunião.wav")
            .to_string();
        let title = wav_path
            .file_stem()
            .and_then(|n| n.to_str())
            .unwrap_or("VoxBuffer Reunião")
            .to_string();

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

        let now = now_iso_utc();
        let marker_text = if trigger_offset_sec >= 1.0 {
            format!(
                "Início do Modo Reunião (os {} anteriores foram aproveitados automaticamente)",
                format_timestamp(trigger_offset_sec)
            )
        } else {
            "Início do Modo Reunião".to_string()
        };

        let initial_notes = vec![TimestampedNote {
            id: uuid::Uuid::new_v4().to_string(),
            timestamp_sec: trigger_offset_sec,
            text: marker_text,
            created_at: now.clone(),
            updated_at: now.clone(),
            is_marker: true,
        }];

        let session = RecordingSession {
            id: session_id,
            title,
            created_at: now,
            mode: RecordingMode::Continuous,
            sample_rate,
            duration_sec: writer.duration_sec(),
            trigger_offset_sec: Some(trigger_offset_sec),
            audio_file: wav_file_name,
            saved_path: Some(wav_path.to_string_lossy().to_string()),
            waveform_peaks: Vec::new(),
            notes: initial_notes,
        };

        save_session_metadata(&output_dir, &session)?;
        core.draft_notes.clear();
        core.state = InternalState::Continuous(ActiveContinuous {
            session: session.clone(),
            writer,
            trigger_sample: snapshot_end_sample,
            output_dir,
            wav_path,
            audio_format,
        });

        Ok(session)
    }

    /// Action 2 (Stop): Finalizes the active meeting WAV header, optionally transcodes
    /// to compact 64 kbps mono MP3, saves metadata, clears the ring buffer, and returns to `Buffering`.
    pub fn stop_continuous(&self) -> Result<RecordingSession, EngineError> {
        let _op = self.op_lock.lock().unwrap();

        let active = {
            let mut core = self.core.lock().unwrap();
            let prev = std::mem::replace(&mut core.state, InternalState::Buffering);
            match prev {
                InternalState::Continuous(active) => {
                    core.ring_buffer.clear();
                    core.clear_buffer_peaks();
                    core.draft_notes.clear();
                    active
                }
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

        if active.audio_format == AudioFormat::Mp3 {
            let mp3_path = active.wav_path.with_extension("mp3");
            if transcode_wav_to_mp3(&active.wav_path, &mp3_path).is_ok() {
                let _ = fs::remove_file(&active.wav_path);
                let mp3_file_name = mp3_path
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("VoxBuffer Reunião.mp3")
                    .to_string();
                session.audio_file = mp3_file_name;
                session.saved_path = Some(mp3_path.to_string_lossy().to_string());
            }
        }

        save_session_metadata(&active.output_dir, &session)?;
        Ok(session)
    }

    pub fn snapshot(&self) -> EngineSnapshot {
        let core = self.core.lock().unwrap();
        let active_session = match &core.state {
            InternalState::Continuous(active) => Some(active.session.clone()),
            _ => None,
        };

        EngineSnapshot {
            state: core.state_kind(),
            sample_rate: core.sample_rate,
            buffer_capacity_sec: core.buffer_capacity_sec(),
            buffer_filled_sec: core.buffer_filled_sec(),
            continuous_elapsed_sec: core.continuous_elapsed_sec(),
            total_samples_written: core.ring_buffer.total_samples_written(),
            active_session,
            draft_notes: Vec::new(),
            live_peaks: core.buffer_waveform_bars(),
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
            live_peaks: core.buffer_waveform_bars(),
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
    fn highlight_resets_buffer_immediately_and_meeting_adds_start_marker() {
        let dir = tempdir().unwrap();
        let mut settings = AppSettings::with_default_output_dir(dir.path().to_path_buf());
        settings.buffer_minutes = 1;
        assert_eq!(settings.audio_format, AudioFormat::Mp3);
        assert!(!settings.soft_limiter);
        assert!(!settings.high_pass_filter);

        let sr = 16_000_u32;
        let engine = RecorderEngine::new(&settings, sr);
        let meter = MeterReadings::default();

        // 1. Push 4 seconds of audio while buffering
        let four_sec: Vec<i16> = (0..64_000).map(|i| ((i % 40) as i16) * 100).collect();
        engine.process_pcm_chunk(&four_sec, meter);
        assert!((engine.snapshot().buffer_filled_sec - 4.0).abs() < 1e-6);

        // 2. Save Highlight -> writes compact MP3 directly to output_dir and resets buffer to 0
        let highlight = engine.save_buffer_only().unwrap();
        assert_eq!(highlight.mode, RecordingMode::BufferOnly);
        assert!((highlight.duration_sec - 4.0).abs() < 1e-6);
        assert!(highlight.audio_file.starts_with("VoxBuffer Highlight "));
        assert!(highlight.audio_file.ends_with(".mp3"));
        assert!(dir.path().join(&highlight.audio_file).exists());
        assert_eq!(engine.snapshot().buffer_filled_sec, 0.0);

        // 3. Push 3 seconds into fresh buffer and start Modo Reunião
        let three_sec: Vec<i16> = (0..48_000).map(|i| -((i % 50) as i16) * 90).collect();
        engine.process_pcm_chunk(&three_sec, meter);
        let active = engine.start_continuous_from_buffer().unwrap();
        assert_eq!(active.mode, RecordingMode::Continuous);
        assert_eq!(active.trigger_offset_sec, Some(3.0));
        assert_eq!(active.notes.len(), 1);
        assert!(active.notes[0].is_marker);
        assert!((active.notes[0].timestamp_sec - 3.0).abs() < 1e-6);

        // 4. Record 2 more seconds and add a user note at 5.0s
        let two_sec: Vec<i16> = (0..32_000).map(|i| ((i % 30) as i16) * 80).collect();
        engine.process_pcm_chunk(&two_sec, meter);
        engine
            .add_live_note("Decisão fechada na reunião".into(), None, None)
            .unwrap();

        // 5. Stop Modo Reunião -> 5s MP3, marker + user note, buffer reset to 0
        let finished = engine.stop_continuous().unwrap();
        assert!((finished.duration_sec - 5.0).abs() < 1e-6);
        assert!(finished.audio_file.starts_with("VoxBuffer Reunião "));
        assert!(finished.audio_file.ends_with(".mp3"));
        assert_eq!(finished.notes.len(), 2);
        assert!(finished.notes[0].is_marker);
        assert!(!finished.notes[1].is_marker);
        assert_eq!(engine.snapshot().buffer_filled_sec, 0.0);

        let reloaded = load_session(dir.path(), &finished.id).unwrap();
        assert_eq!(reloaded.notes.len(), 2);
        assert!(dir.path().join(&finished.audio_file).exists());
    }

    #[test]
    fn buffer_waveform_tracks_midpoint_peak_and_expires_old_peaks() {
        let dir = tempdir().unwrap();
        let mut settings = AppSettings::with_default_output_dir(dir.path().to_path_buf());
        settings.buffer_minutes = 1; // 60 seconds total
        let sr = 8_000_u32;
        let engine = RecorderEngine::new(&settings, sr);
        let meter = MeterReadings::default();

        let quiet_sec = vec![200_i16; sr as usize];
        let shout_sec = vec![30_000_i16; sr as usize];

        // 29s quiet + 1s shout at midpoint + 30s quiet = full 60s buffer
        for _ in 0..29 {
            engine.process_pcm_chunk(&quiet_sec, meter);
        }
        engine.process_pcm_chunk(&shout_sec, meter);
        for _ in 0..30 {
            engine.process_pcm_chunk(&quiet_sec, meter);
        }

        let bars = engine.snapshot().live_peaks;
        assert_eq!(bars.len(), BUFFER_WAVEFORM_BARS);
        let (peak_idx, peak_val) = bars
            .iter()
            .enumerate()
            .max_by(|a, b| a.1.partial_cmp(b.1).unwrap())
            .unwrap();
        assert!(*peak_val > 0.85, "expected shout peak > 0.85, got {}", peak_val);
        // Shout occurred 30s ago in a 60s buffer -> right around the middle (col 200..220 of 420)
        assert!(
            (198..=222).contains(&peak_idx),
            "expected shout near midpoint, got col {}",
            peak_idx
        );

        // Push 35 more seconds of quiet -> shout has left the 60s buffer
        for _ in 0..35 {
            engine.process_pcm_chunk(&quiet_sec, meter);
        }
        let after = engine.snapshot().live_peaks;
        let max_after = after.iter().copied().fold(0.0_f32, f32::max);
        assert!(
            max_after < 0.05,
            "expected expired shout to vanish from buffer waveform, got {}",
            max_after
        );
    }
}
