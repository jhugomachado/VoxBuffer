import {
  ActionFeedback,
  AppSettings,
  AudioDeviceInfo,
  DEFAULT_HOTKEYS,
  DraftNoteStatus,
  EngineSnapshot,
  EngineStateKind,
  HotkeyAction,
  InitialAppState,
  LiveAnchor,
  MeterReadings,
  RecordingSession,
  TelemetryPayload,
  TimestampedNote,
} from "../types/voxbuffer";
import { formatClock, normalizeHotkeyFromEvent } from "../utils/format";

type Listener<T> = (payload: T) => void;

const MOCK_SAMPLE_RATE = 48_000;
const SYNTH_WAV_SR = 16_000;

function makeId(prefix = "id"): string {
  return `${prefix}_${Math.random().toString(36).slice(2, 9)}_${Date.now().toString(36)}`;
}

function generatePeaks(count: number, seed = 1, boost = 1): number[] {
  const out: number[] = [];
  for (let i = 0; i < count; i++) {
    const wave =
      0.32 +
      0.24 * Math.sin(i * 0.27 + seed) +
      0.18 * Math.cos(i * 0.71 + seed * 1.7) +
      0.14 * Math.sin(i * 1.43 + seed * 0.3);
    const pause = i % 19 === 0 || i % 29 === 0 ? 0.25 : 1.0;
    out.push(Math.max(0.06, Math.min(0.96, wave * pause * boost)));
  }
  return out;
}

function createPlayableWavBlob(durationSec: number, seed = 1): string {
  const safeDur = Math.max(2, Math.min(600, Math.round(durationSec)));
  const totalSamples = safeDur * SYNTH_WAV_SR;
  const dataBytes = totalSamples * 2;
  const buf = new ArrayBuffer(44 + dataBytes);
  const view = new DataView(buf);

  const writeStr = (offset: number, s: string) => {
    for (let i = 0; i < s.length; i++) {
      view.setUint8(offset + i, s.charCodeAt(i));
    }
  };

  writeStr(0, "RIFF");
  view.setUint32(4, 36 + dataBytes, true);
  writeStr(8, "WAVE");
  writeStr(12, "fmt ");
  view.setUint32(16, 16, true);
  view.setUint16(20, 1, true);
  view.setUint16(22, 1, true);
  view.setUint32(24, SYNTH_WAV_SR, true);
  view.setUint32(28, SYNTH_WAV_SR * 2, true);
  view.setUint16(32, 2, true);
  view.setUint16(34, 16, true);
  writeStr(36, "data");
  view.setUint32(40, dataBytes, true);

  // Subtle speech-cadence warm tone so playback & seeking are clearly audible and distinguishable.
  const baseFreq = 165 + (seed % 5) * 28;
  for (let i = 0; i < totalSamples; i++) {
    const t = i / SYNTH_WAV_SR;
    const phraseEnv = Math.max(
      0.08,
      0.5 + 0.5 * Math.sin(2 * Math.PI * 0.45 * t + seed)
    );
    const freqShift = Math.sin(2 * Math.PI * 0.2 * t) * 18;
    const tone =
      0.55 * Math.sin(2 * Math.PI * (baseFreq + freqShift) * t) +
      0.25 * Math.sin(2 * Math.PI * (baseFreq * 1.5) * t);
    const sample = Math.max(-1, Math.min(1, tone * phraseEnv * 0.18));
    view.setInt16(44 + i * 2, Math.round(sample * 32767), true);
  }

  const blob = new Blob([buf], { type: "audio/wav" });
  return URL.createObjectURL(blob);
}

class MockVoxBufferBackend {
  private settings: AppSettings;
  private devices: AudioDeviceInfo[];
  private state: EngineStateKind = "buffering";
  private totalSamplesWritten = 42 * MOCK_SAMPLE_RATE; // start with 42s already in buffer
  private bufferLenSamples = 42 * MOCK_SAMPLE_RATE;
  private continuousStartSamples = 0;
  private continuousTriggerOffsetSec = 0;
  private activeSession: RecordingSession | null = null;
  private sessions: RecordingSession[] = [];
  private draftNotes: Array<{
    id: string;
    captured_at_sample: number;
    text: string;
    created_at: string;
  }> = [];
  private livePeaks: number[] = generatePeaks(120, 3, 0.72);
  private lastMeter: MeterReadings = {
    rms_db: -24,
    peak_db: -14,
    peak_linear: 0.2,
    clipped: false,
    limiter_active: false,
  };
  private audioUrls = new Map<string, string>();
  private hotkeysSuspended = false;

  private telemetryListeners = new Set<Listener<TelemetryPayload>>();
  private sessionsListeners = new Set<Listener<void>>();
  private feedbackListeners = new Set<Listener<ActionFeedback>>();
  private focusNoteListeners = new Set<Listener<LiveAnchor>>();
  private settingsListeners = new Set<Listener<AppSettings>>();

  private tickCount = 0;

  constructor() {
    this.devices = [
      {
        id: "Microfone Array (Realtek(R) Audio)",
        name: "Microfone Array (Realtek(R) Audio)",
        is_default: true,
        sample_rate: 48_000,
        channels: 2,
      },
      {
        id: "Headset USB (Logitech H390)",
        name: "Headset USB (Logitech H390)",
        is_default: false,
        sample_rate: 48_000,
        channels: 1,
      },
      {
        id: "Microfone Condensador (USB PnP)",
        name: "Microfone Condensador (USB PnP)",
        is_default: false,
        sample_rate: 44_100,
        channels: 1,
      },
    ];

    this.settings = {
      buffer_minutes: 5,
      selected_device_id: null,
      gain_db: 6.0,
      soft_limiter: true,
      high_pass_filter: true,
      output_dir: "C:\\Users\\Usuario\\Music\\VoxBuffer",
      hotkeys: { ...DEFAULT_HOTKEYS },
      minimize_to_tray: true,
      auto_start: true,
      sound_feedback: true,
      theme: "dark",
    };

    const now = Date.now();
    const s1: RecordingSession = {
      id: "20261214_111500_demo01",
      title: "Alinhamento Sprint — Decisão de Arquitetura",
      created_at: new Date(now - 3600 * 1000).toISOString(),
      mode: "continuous",
      sample_rate: 48_000,
      duration_sec: 168,
      trigger_offset_sec: 72,
      audio_file: "audio.wav",
      waveform_peaks: generatePeaks(220, 7, 0.9),
      notes: [
        {
          id: "note_demo_1",
          timestamp_sec: 28,
          text: "Contexto levantado antes do trigger (ainda no buffer)",
          created_at: new Date(now - 3550 * 1000).toISOString(),
          updated_at: new Date(now - 3550 * 1000).toISOString(),
        },
        {
          id: "note_demo_2",
          timestamp_sec: 84,
          text: "Definido prazo de entrega para sexta-feira às 16h",
          created_at: new Date(now - 3500 * 1000).toISOString(),
          updated_at: new Date(now - 3500 * 1000).toISOString(),
        },
        {
          id: "note_demo_3",
          timestamp_sec: 132,
          text: "Ação: enviar ata resumida para o time de produto",
          created_at: new Date(now - 3450 * 1000).toISOString(),
          updated_at: new Date(now - 3450 * 1000).toISOString(),
        },
      ],
    };

    const s2: RecordingSession = {
      id: "20261214_094000_demo02",
      title: "Highlight — Requisitos do Cliente",
      created_at: new Date(now - 7200 * 1000).toISOString(),
      mode: "buffer_only",
      sample_rate: 48_000,
      duration_sec: 95,
      trigger_offset_sec: null,
      audio_file: "audio.wav",
      waveform_peaks: generatePeaks(160, 12, 0.85),
      notes: [
        {
          id: "note_demo_4",
          timestamp_sec: 41,
          text: "Cliente pediu suporte a atalhos personalizados no Windows",
          created_at: new Date(now - 7150 * 1000).toISOString(),
          updated_at: new Date(now - 7150 * 1000).toISOString(),
        },
      ],
    };

    this.sessions = [s1, s2];
    this.audioUrls.set(s1.id, createPlayableWavBlob(s1.duration_sec, 1));
    this.audioUrls.set(s2.id, createPlayableWavBlob(s2.duration_sec, 2));

    if (typeof window !== "undefined") {
      window.setInterval(() => this.tick(), 50);
      window.addEventListener("keydown", (e) => this.handleWindowKeydown(e));
    }
  }

  private tick() {
    this.tickCount += 1;
    const dtSamples = Math.round(MOCK_SAMPLE_RATE * 0.05);
    const maxCapSamples = this.settings.buffer_minutes * 60 * MOCK_SAMPLE_RATE;

    if (this.state !== "paused") {
      this.totalSamplesWritten += dtSamples;
      this.bufferLenSamples = Math.min(
        maxCapSamples,
        this.bufferLenSamples + dtSamples
      );

      // Realistic voice-like RMS/Peak simulation affected by gain_db and soft_limiter
      const t = this.tickCount * 0.05;
      const speechActivity =
        0.18 +
        0.22 * Math.max(0, Math.sin(t * 2.3)) +
        0.14 * Math.max(0, Math.sin(t * 5.7 + 1.2));
      const gainFactor = Math.pow(10, this.settings.gain_db / 20);
      const rawPeak = speechActivity * 0.28 * gainFactor;

      let limiterActive = false;
      let clipped = false;
      let peakLin = rawPeak;
      if (this.settings.soft_limiter && rawPeak > 0.707) {
        limiterActive = true;
        peakLin =
          0.707 + (1 - 0.707) * Math.tanh((rawPeak - 0.707) / (1 - 0.707));
      } else if (!this.settings.soft_limiter && rawPeak >= 0.999) {
        clipped = true;
        peakLin = 1.0;
      }

      const rmsLin = peakLin * 0.52;
      const toDb = (lin: number) =>
        lin <= 0.001 ? -60 : Math.max(-60, Math.min(0, 20 * Math.log10(lin)));

      this.lastMeter = {
        rms_db: toDb(rmsLin),
        peak_db: toDb(peakLin),
        peak_linear: Math.min(1, peakLin),
        clipped,
        limiter_active: limiterActive,
      };

      this.livePeaks = [...this.livePeaks.slice(1), Math.min(1, peakLin)];

      if (this.state === "continuous_recording" && this.activeSession) {
        const contSec =
          (this.totalSamplesWritten - this.continuousStartSamples) /
          MOCK_SAMPLE_RATE;
        this.activeSession.duration_sec =
          this.continuousTriggerOffsetSec + contSec;
      }
    } else {
      this.lastMeter = {
        rms_db: -60,
        peak_db: -60,
        peak_linear: 0,
        clipped: false,
        limiter_active: false,
      };
    }

    const payload = this.getTelemetryPayload();
    this.telemetryListeners.forEach((cb) => cb(payload));
  }

  private handleWindowKeydown(e: KeyboardEvent) {
    if (this.hotkeysSuspended) return;
    const norm = normalizeHotkeyFromEvent(e);
    if (!norm.ok) return;

    const entries = Object.entries(this.settings.hotkeys) as Array<
      [HotkeyAction, string]
    >;
    const matched = entries.find(([, acc]) => acc === norm.accelerator);
    if (!matched) return;

    e.preventDefault();
    const [action] = matched;
    if (action === "save_buffer") {
      const s = this.saveBufferOnly();
      this.emitFeedback({
        kind: "buffer_saved",
        message: `Highlight salvo: ${s.title}`,
        session_id: s.id,
      });
    } else if (action === "toggle_continuous_recording") {
      if (this.state === "continuous_recording") {
        const s = this.stopContinuous();
        this.emitFeedback({
          kind: "continuous_stopped",
          message: `Gravação finalizada: ${s.title}`,
          session_id: s.id,
        });
      } else {
        const s = this.startContinuous();
        this.emitFeedback({
          kind: "continuous_started",
          message: "Buffer salvo — gravação contínua iniciada",
          session_id: s.id,
        });
      }
    } else if (action === "quick_note") {
      const anchor = this.captureLiveAnchor();
      this.focusNoteListeners.forEach((cb) => cb(anchor));
    } else if (action === "toggle_pause_buffer") {
      const st = this.togglePause();
      this.emitFeedback({
        kind: st === "paused" ? "mic_paused" : "mic_resumed",
        message: st === "paused" ? "Buffer em pausa" : "Buffer retomado",
        session_id: null,
      });
    }
  }

  private emitFeedback(fb: ActionFeedback) {
    this.feedbackListeners.forEach((cb) => cb(fb));
  }

  private emitSessionsChanged() {
    this.sessionsListeners.forEach((cb) => cb());
  }

  private activeDeviceName(): string {
    if (this.settings.selected_device_id) {
      return this.settings.selected_device_id;
    }
    return this.devices[0]?.name ?? "Microfone Padrão";
  }

  private getTelemetryPayload(): TelemetryPayload {
    const capSec = this.settings.buffer_minutes * 60;
    const filledSec = Math.min(
      capSec,
      this.bufferLenSamples / MOCK_SAMPLE_RATE
    );
    const contSec =
      this.state === "continuous_recording"
        ? (this.totalSamplesWritten - this.continuousStartSamples) /
          MOCK_SAMPLE_RATE
        : 0;

    return {
      state: this.state,
      sample_rate: MOCK_SAMPLE_RATE,
      buffer_capacity_sec: capSec,
      buffer_filled_sec: filledSec,
      continuous_elapsed_sec: contSec,
      total_samples_written: this.totalSamplesWritten,
      meter: this.lastMeter,
      live_peaks: [...this.livePeaks],
      mic_error: null,
      active_device_name: this.activeDeviceName(),
    };
  }

  getInitialState(): InitialAppState {
    return {
      settings: { ...this.settings, hotkeys: { ...this.settings.hotkeys } },
      snapshot: this.getEngineSnapshot(),
      sessions: this.listSessions(),
      devices: [...this.devices],
      mic_error: null,
      active_device_name: this.activeDeviceName(),
    };
  }

  listAudioDevices(): AudioDeviceInfo[] {
    return [...this.devices];
  }

  listSessions(): RecordingSession[] {
    return this.sessions.map((s) => ({
      ...s,
      notes: [...s.notes],
      waveform_peaks: [...s.waveform_peaks],
    }));
  }

  getSession(id: string): RecordingSession {
    const found = this.sessions.find((s) => s.id === id);
    if (!found) throw new Error(`Sessão não encontrada: ${id}`);
    return { ...found, notes: [...found.notes], waveform_peaks: [...found.waveform_peaks] };
  }

  getEngineSnapshot(): EngineSnapshot {
    const startSample = this.totalSamplesWritten - this.bufferLenSamples;
    const draftStatuses: DraftNoteStatus[] =
      this.state === "continuous_recording"
        ? []
        : this.draftNotes.map((d) => {
            const inBuf = d.captured_at_sample >= startSample;
            const offset = inBuf
              ? (d.captured_at_sample - startSample) / MOCK_SAMPLE_RATE
              : 0;
            const age =
              (this.totalSamplesWritten - d.captured_at_sample) /
              MOCK_SAMPLE_RATE;
            return {
              id: d.id,
              text: d.text,
              created_at: d.created_at,
              captured_at_sample: d.captured_at_sample,
              offset_from_buffer_start_sec: Math.round(offset * 100) / 100,
              age_sec: Math.round(age * 100) / 100,
              in_buffer: inBuf,
            };
          });

    const t = this.getTelemetryPayload();
    return {
      state: t.state,
      sample_rate: t.sample_rate,
      buffer_capacity_sec: t.buffer_capacity_sec,
      buffer_filled_sec: t.buffer_filled_sec,
      continuous_elapsed_sec: t.continuous_elapsed_sec,
      total_samples_written: t.total_samples_written,
      active_session: this.activeSession
        ? { ...this.activeSession, notes: [...this.activeSession.notes] }
        : null,
      draft_notes: draftStatuses,
      live_peaks: t.live_peaks,
      meter: t.meter,
    };
  }

  saveBufferOnly(): RecordingSession {
    const filledSec = Math.max(2, Math.round(this.bufferLenSamples / MOCK_SAMPLE_RATE));
    const startSample = this.totalSamplesWritten - this.bufferLenSamples;
    const id = makeId("hl");
    const nowIso = new Date().toISOString();
    const d = new Date();
    const hm = `${String(d.getHours()).padStart(2, "0")}:${String(d.getMinutes()).padStart(2, "0")}`;

    let notes: TimestampedNote[] = [];
    if (this.state === "continuous_recording" && this.activeSession) {
      const winStart = Math.max(0, this.activeSession.duration_sec - filledSec);
      notes = this.activeSession.notes
        .filter((n) => n.timestamp_sec >= winStart)
        .map((n) => ({
          ...n,
          timestamp_sec: Math.round((n.timestamp_sec - winStart) * 100) / 100,
        }));
    } else {
      notes = this.draftNotes
        .filter((n) => n.captured_at_sample >= startSample)
        .map((n) => ({
          id: n.id,
          timestamp_sec:
            Math.round(
              ((n.captured_at_sample - startSample) / MOCK_SAMPLE_RATE) * 100
            ) / 100,
          text: n.text,
          created_at: n.created_at,
          updated_at: n.created_at,
        }))
        .sort((a, b) => a.timestamp_sec - b.timestamp_sec);
    }

    const session: RecordingSession = {
      id,
      title: `Highlight ${hm}`,
      created_at: nowIso,
      mode: "buffer_only",
      sample_rate: MOCK_SAMPLE_RATE,
      duration_sec: filledSec,
      trigger_offset_sec: null,
      audio_file: "audio.wav",
      waveform_peaks: generatePeaks(Math.min(400, Math.max(80, filledSec * 3)), Date.now() % 20),
      notes,
    };

    this.audioUrls.set(id, createPlayableWavBlob(filledSec, Date.now() % 7));
    this.sessions = [session, ...this.sessions];
    this.emitSessionsChanged();
    return this.getSession(id);
  }

  startContinuous(): RecordingSession {
    if (this.state === "continuous_recording") {
      throw new Error("Já existe uma gravação contínua em andamento");
    }
    const filledSec = Math.round((this.bufferLenSamples / MOCK_SAMPLE_RATE) * 100) / 100;
    const startSample = this.totalSamplesWritten - this.bufferLenSamples;
    const id = makeId("rec");
    const d = new Date();
    const hm = `${String(d.getHours()).padStart(2, "0")}:${String(d.getMinutes()).padStart(2, "0")}`;

    const mappedNotes: TimestampedNote[] = this.draftNotes
      .filter((n) => n.captured_at_sample >= startSample)
      .map((n) => ({
        id: n.id,
        timestamp_sec:
          Math.round(
            ((n.captured_at_sample - startSample) / MOCK_SAMPLE_RATE) * 100
          ) / 100,
        text: n.text,
        created_at: n.created_at,
        updated_at: n.created_at,
      }))
      .sort((a, b) => a.timestamp_sec - b.timestamp_sec);

    this.draftNotes = [];
    this.continuousStartSamples = this.totalSamplesWritten;
    this.continuousTriggerOffsetSec = filledSec;
    this.state = "continuous_recording";

    const session: RecordingSession = {
      id,
      title: `Reunião ${hm}`,
      created_at: new Date().toISOString(),
      mode: "continuous",
      sample_rate: MOCK_SAMPLE_RATE,
      duration_sec: filledSec,
      trigger_offset_sec: filledSec,
      audio_file: "audio.wav",
      waveform_peaks: [],
      notes: mappedNotes,
    };

    this.activeSession = session;
    this.sessions = [session, ...this.sessions];
    this.emitSessionsChanged();
    return { ...session, notes: [...session.notes] };
  }

  stopContinuous(): RecordingSession {
    if (this.state !== "continuous_recording" || !this.activeSession) {
      throw new Error("Nenhuma gravação contínua em andamento");
    }
    const contSec =
      (this.totalSamplesWritten - this.continuousStartSamples) /
      MOCK_SAMPLE_RATE;
    const finalDur = Math.max(
      2,
      Math.round((this.continuousTriggerOffsetSec + contSec) * 100) / 100
    );

    const finalized: RecordingSession = {
      ...this.activeSession,
      duration_sec: finalDur,
      waveform_peaks: generatePeaks(
        Math.min(600, Math.max(100, Math.round(finalDur * 3))),
        Date.now() % 19
      ),
      notes: [...this.activeSession.notes],
    };

    this.audioUrls.set(
      finalized.id,
      createPlayableWavBlob(finalDur, Date.now() % 9)
    );
    this.sessions = this.sessions.map((s) =>
      s.id === finalized.id ? finalized : s
    );
    this.activeSession = null;
    this.state = "buffering";
    this.emitSessionsChanged();
    return this.getSession(finalized.id);
  }

  togglePause(): EngineStateKind {
    if (this.state === "continuous_recording") {
      throw new Error("Pare a gravação contínua antes de pausar");
    }
    this.state = this.state === "paused" ? "buffering" : "paused";
    return this.state;
  }

  captureLiveAnchor(): LiveAnchor {
    return {
      captured_at_sample: this.totalSamplesWritten,
      continuous_elapsed_sec:
        this.state === "continuous_recording" && this.activeSession
          ? this.activeSession.duration_sec
          : null,
      state: this.state,
    };
  }

  addLiveNote(
    text: string,
    anchorSample?: number,
    targetElapsedSec?: number
  ): EngineSnapshot {
    const clean = text.trim();
    if (!clean) return this.getEngineSnapshot();
    const now = new Date().toISOString();

    if (this.state === "continuous_recording" && this.activeSession) {
      const maxDur = this.activeSession.duration_sec;
      const ts = Math.max(
        0,
        Math.min(maxDur, targetElapsedSec ?? maxDur)
      );
      this.activeSession.notes.push({
        id: makeId("note"),
        timestamp_sec: Math.round(ts * 100) / 100,
        text: clean,
        created_at: now,
        updated_at: now,
      });
      this.activeSession.notes.sort(
        (a, b) => a.timestamp_sec - b.timestamp_sec
      );
      this.sessions = this.sessions.map((s) =>
        s.id === this.activeSession!.id
          ? { ...this.activeSession!, notes: [...this.activeSession!.notes] }
          : s
      );
      this.emitSessionsChanged();
    } else {
      const captured = Math.min(
        this.totalSamplesWritten,
        anchorSample ?? this.totalSamplesWritten
      );
      this.draftNotes.push({
        id: makeId("draft"),
        captured_at_sample: captured,
        text: clean,
        created_at: now,
      });
    }

    return this.getEngineSnapshot();
  }

  updateLiveNote(noteId: string, text: string): EngineSnapshot {
    const clean = text.trim();
    if (this.state === "continuous_recording" && this.activeSession) {
      this.activeSession.notes = this.activeSession.notes.map((n) =>
        n.id === noteId
          ? { ...n, text: clean, updated_at: new Date().toISOString() }
          : n
      );
      this.sessions = this.sessions.map((s) =>
        s.id === this.activeSession!.id ? { ...this.activeSession! } : s
      );
    } else {
      this.draftNotes = this.draftNotes.map((d) =>
        d.id === noteId ? { ...d, text: clean } : d
      );
    }
    return this.getEngineSnapshot();
  }

  deleteLiveNote(noteId: string): EngineSnapshot {
    if (this.state === "continuous_recording" && this.activeSession) {
      this.activeSession.notes = this.activeSession.notes.filter(
        (n) => n.id !== noteId
      );
      this.sessions = this.sessions.map((s) =>
        s.id === this.activeSession!.id ? { ...this.activeSession! } : s
      );
    } else {
      this.draftNotes = this.draftNotes.filter((d) => d.id !== noteId);
    }
    return this.getEngineSnapshot();
  }

  addSessionNote(
    sessionId: string,
    timestampSec: number,
    text: string
  ): RecordingSession {
    const clean = text.trim();
    if (!clean) throw new Error("Texto da nota vazio");
    const target = this.sessions.find((s) => s.id === sessionId);
    if (!target) throw new Error("Sessão não encontrada");
    const now = new Date().toISOString();
    target.notes.push({
      id: makeId("note"),
      timestamp_sec:
        Math.round(
          Math.max(0, Math.min(target.duration_sec, timestampSec)) * 100
        ) / 100,
      text: clean,
      created_at: now,
      updated_at: now,
    });
    target.notes.sort((a, b) => a.timestamp_sec - b.timestamp_sec);
    this.emitSessionsChanged();
    return this.getSession(sessionId);
  }

  updateSessionNote(
    sessionId: string,
    noteId: string,
    text: string,
    timestampSec?: number
  ): RecordingSession {
    const target = this.sessions.find((s) => s.id === sessionId);
    if (!target) throw new Error("Sessão não encontrada");
    target.notes = target.notes.map((n) =>
      n.id === noteId
        ? {
            ...n,
            text: text.trim(),
            timestamp_sec:
              timestampSec !== undefined
                ? Math.round(
                    Math.max(0, Math.min(target.duration_sec, timestampSec)) *
                      100
                  ) / 100
                : n.timestamp_sec,
            updated_at: new Date().toISOString(),
          }
        : n
    );
    target.notes.sort((a, b) => a.timestamp_sec - b.timestamp_sec);
    this.emitSessionsChanged();
    return this.getSession(sessionId);
  }

  deleteSessionNote(sessionId: string, noteId: string): RecordingSession {
    const target = this.sessions.find((s) => s.id === sessionId);
    if (!target) throw new Error("Sessão não encontrada");
    target.notes = target.notes.filter((n) => n.id !== noteId);
    this.emitSessionsChanged();
    return this.getSession(sessionId);
  }

  renameSession(sessionId: string, title: string): RecordingSession {
    const clean = title.trim();
    if (!clean) throw new Error("Título inválido");
    const target = this.sessions.find((s) => s.id === sessionId);
    if (!target) throw new Error("Sessão não encontrada");
    target.title = clean;
    this.emitSessionsChanged();
    return this.getSession(sessionId);
  }

  deleteSession(sessionId: string): void {
    if (this.activeSession?.id === sessionId) {
      throw new Error("Não é possível excluir a gravação em andamento");
    }
    this.sessions = this.sessions.filter((s) => s.id !== sessionId);
    const url = this.audioUrls.get(sessionId);
    if (url) {
      URL.revokeObjectURL(url);
      this.audioUrls.delete(sessionId);
    }
    this.emitSessionsChanged();
  }

  exportSessionMarkdown(sessionId: string): string {
    const s = this.getSession(sessionId);
    const lines = [
      `# ${s.title}`,
      "",
      `- **Modo:** ${
        s.mode === "buffer_only"
          ? "Highlight (Buffer)"
          : "Buffer + Gravação Contínua"
      }`,
      `- **Duração:** ${formatClock(s.duration_sec)}`,
    ];
    if (s.trigger_offset_sec !== null) {
      lines.push(
        `- **Início da gravação contínua:** ${formatClock(s.trigger_offset_sec)}`
      );
    }
    lines.push("", "## Notas com Timestamp", "");
    if (s.notes.length === 0) {
      lines.push("_Nenhuma nota registrada nesta gravação._");
    } else {
      for (const n of s.notes) {
        lines.push(`- **[${formatClock(n.timestamp_sec)}]** ${n.text}`);
      }
    }
    return lines.join("\n");
  }

  updateSettings(newSettings: AppSettings): AppSettings {
    if (
      newSettings.selected_device_id !== this.settings.selected_device_id &&
      this.state === "continuous_recording"
    ) {
      throw new Error(
        "Pare a gravação contínua antes de trocar o microfone."
      );
    }
    const clampedMin = Math.max(1, Math.min(60, Math.round(newSettings.buffer_minutes)));
    const maxSamples = clampedMin * 60 * MOCK_SAMPLE_RATE;
    this.bufferLenSamples = Math.min(this.bufferLenSamples, maxSamples);

    this.settings = {
      ...newSettings,
      buffer_minutes: clampedMin,
      gain_db: Math.max(-12, Math.min(30, newSettings.gain_db)),
      hotkeys: { ...newSettings.hotkeys },
    };
    this.settingsListeners.forEach((cb) => cb(this.settings));
    return { ...this.settings, hotkeys: { ...this.settings.hotkeys } };
  }

  setHotkeysSuspended(suspended: boolean) {
    this.hotkeysSuspended = suspended;
  }

  getAudioUrl(sessionId: string): string {
    return this.audioUrls.get(sessionId) ?? "";
  }

  onTelemetry(cb: Listener<TelemetryPayload>): () => void {
    this.telemetryListeners.add(cb);
    return () => this.telemetryListeners.delete(cb);
  }

  onSessionsChanged(cb: Listener<void>): () => void {
    this.sessionsListeners.add(cb);
    return () => this.sessionsListeners.delete(cb);
  }

  onActionFeedback(cb: Listener<ActionFeedback>): () => void {
    this.feedbackListeners.add(cb);
    return () => this.feedbackListeners.delete(cb);
  }

  onFocusNote(cb: Listener<LiveAnchor>): () => void {
    this.focusNoteListeners.add(cb);
    return () => this.focusNoteListeners.delete(cb);
  }

  onSettingsChanged(cb: Listener<AppSettings>): () => void {
    this.settingsListeners.add(cb);
    return () => this.settingsListeners.delete(cb);
  }
}

export const mockBackend = new MockVoxBufferBackend();
