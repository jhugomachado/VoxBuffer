export type RecordingMode = "buffer_only" | "continuous";

export type EngineStateKind = "paused" | "buffering" | "continuous_recording";

export type HotkeyAction =
  | "save_buffer"
  | "toggle_continuous_recording"
  | "quick_note"
  | "toggle_pause_buffer";

export type ThemeMode = "dark" | "light";

export type AudioFormat = "mp3" | "wav";

export interface AppSettings {
  buffer_minutes: number;
  selected_device_id: string | null;
  gain_db: number;
  soft_limiter: boolean;
  high_pass_filter: boolean;
  voice_enhance: boolean;
  audio_format: AudioFormat;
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
  is_marker?: boolean;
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
  saved_path?: string | null;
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
  mic_monitoring: boolean;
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
  file_path?: string | null;
}

export interface HighlightPopupPayload {
  file_name: string;
  file_path: string;
  folder_path: string;
  duration_sec: number;
  seq: number;
}

export interface KeyTestedPayload {
  accelerator: string;
  label: string;
  allowed: boolean;
  warning: string | null;
}

export const HOTKEY_METADATA: Record<
  HotkeyAction,
  { label: string; description: string }
> = {
  save_buffer: {
    label: "Salvar Highlight",
    description:
      "Salva os últimos minutos gravados e inicia imediatamente um novo tempo limpo.",
  },
  toggle_continuous_recording: {
    label: "Modo Reunião (Iniciar / Encerrar)",
    description:
      "Aproveita os últimos minutos e abre o bloco de notas para você escrever a ata.",
  },
  toggle_pause_buffer: {
    label: "Pausar / Retomar Microfone",
    description: "Interrompe ou retoma a escuta contínua do microfone.",
  },
  quick_note: {
    label: "Focar na Ata (durante reunião)",
    description: "Traz a janela da reunião para frente para continuar escrevendo.",
  },
};

export const DEFAULT_HOTKEYS: Record<HotkeyAction, string> = {
  save_buffer: "Ctrl+Alt+B",
  toggle_continuous_recording: "Ctrl+Alt+R",
  quick_note: "Ctrl+Alt+N",
  toggle_pause_buffer: "Ctrl+Alt+M",
};
