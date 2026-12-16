pub mod config;
pub mod dsp;
pub mod engine;
pub mod hotkeys;
pub mod mp3_export;
pub mod range_stream;
pub mod ring_buffer;
pub mod session;
pub mod wav_stream;

pub use config::{AppSettings, AudioFormat, SettingsError};
pub use dsp::{AudioProcessor, DspConfig, MeterReadings};
pub use engine::{
    ActionFeedback, ActionKind, DraftNoteStatus, EngineSnapshot, EngineStateKind, RecorderEngine,
    TelemetryPayload,
};
pub use hotkeys::{
    default_hotkeys, is_single_key_allowed, normalize_accelerator, validate_hotkey_map,
    HotkeyAction, HotkeyError,
};
pub use range_stream::{parse_range_header, read_file_range, RangeResult, DEFAULT_STREAM_CHUNK_BYTES};
pub use ring_buffer::AudioRingBuffer;
pub use session::{
    delete_session, export_notes_markdown, list_sessions, load_session, map_draft_notes_to_session,
    resolve_session_audio_path, save_session_metadata, validate_session_id, BufferDraftNote,
    RecordingMode, RecordingSession, SessionError, TimestampedNote,
};
pub use wav_stream::{downsample_peaks, PeakAccumulator, StreamingWavWriter, WavSummary};
