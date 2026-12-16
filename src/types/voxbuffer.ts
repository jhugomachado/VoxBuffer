export type RecordingMode = "buffer_only" | "continuous";

export type EngineStateKind = "paused" | "buffering" | "continuous_recording";

export type HotkeyAction =
  | "save_buffer"
  | "toggle_continuous_recording"
  | "quick_note"
  | "toggle_pause_buffer";

export type ThemeMode = "dark" | "light";

export interface AppSettings {
  buffer_minutes: number;
  selected_device_id: string | null;
  gain_db: number;
  soft_limiter: boolean;
  high_pass_filter: boolean;
  output_dir: string;
  hotkeys: Record<HotkeyAction, string>;
  minimize_to_tray: boolean;
  auto_start: boolean;
  sound_feedback: boolean;
  theme: ThemeMode;
}

export interface MeterReadings {
  rms_db: number;
  peak_db: number;
  peak_linear: number;
  clipped: boolean;
  limiter_active: boolean;
}

export interface TimestampedNote {
  id: string;
  timestamp_sec: number;
  text: string;
  created_at: string;
  updated_at: string;
}

export interface DraftNoteStatus {
  id: string;
  text: string;
  created_at: string;
  captured_at_sample: number;
  offset_from_buffer_start_sec: number;
  age_sec: number;
  in_buffer: boolean;
}

export interface RecordingSession {
  id: string;
  title: string;
  created_at: string;
  mode: RecordingMode;
  sample_rate: number;
  duration_sec: number;
  trigger_offset_sec: number | null;
  audio_file: string;
  waveform_peaks: number[];
  notes: TimestampedNote[];
}

export interface EngineSnapshot {
  state: EngineStateKind;
  sample_rate: number;
  buffer_capacity_sec: number;
  buffer_filled_sec: number;
  continuous_elapsed_sec: number;
  total_samples_written: number;
  active_session: RecordingSession | null;
  draft_notes: DraftNoteStatus[];
  live_peaks: number[];
  meter: MeterReadings;
}

export interface TelemetryPayload {
  state: EngineStateKind;
  sample_rate: number;
  buffer_capacity_sec: number;
  buffer_filled_sec: number;
  continuous_elapsed_sec: number;
  total_samples_written: number;
  meter: MeterReadings;
  live_peaks: number[];
  mic_error: string | null;
  active_device_name: string | null;
}

export interface AudioDeviceInfo {
  id: string;
  name: string;
  is_default: boolean;
  sample_rate: number;
  channels: number;
}

export interface InitialAppState {
  settings: AppSettings;
  snapshot: EngineSnapshot;
  sessions: RecordingSession[];
  devices: AudioDeviceInfo[];
  mic_error: string | null;
  active_device_name: string | null;
}

export interface LiveAnchor {
  captured_at_sample: number;
  continuous_elapsed_sec: number | null;
  state: EngineStateKind;
}

export type ActionKind =
  | "buffer_saved"
  | "continuous_started"
  | "continuous_stopped"
  | "mic_paused"
  | "mic_resumed"
  | "error";

export interface ActionFeedback {
  kind: ActionKind;
  message: string;
  session_id: string | null;
}

export const HOTKEY_METADATA: Record<
  HotkeyAction,
  { label: string; description: string }
> = {
  save_buffer: {
    label: "Salvar Buffer (Highlight)",
    description: "Exporta os últimos X minutos do microfone sem interromper o buffer.",
  },
  toggle_continuous_recording: {
    label: "Salvar e Continuar / Parar",
    description:
      "Salva o buffer e grava continuamente até você pressionar novamente para parar.",
  },
  quick_note: {
    label: "Nota Rápida com Timestamp",
    description: "Traz o VoxBuffer para frente e trava o timestamp atual no editor.",
  },
  toggle_pause_buffer: {
    label: "Pausar / Retomar Microfone",
    description: "Suspende ou retoma a captura contínua do buffer circular.",
  },
};

export const DEFAULT_HOTKEYS: Record<HotkeyAction, string> = {
  save_buffer: "Ctrl+Alt+B",
  toggle_continuous_recording: "Ctrl+Alt+R",
  quick_note: "Ctrl+Alt+N",
  toggle_pause_buffer: "Ctrl+Alt+M",
};
