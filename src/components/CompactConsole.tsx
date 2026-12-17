import React, { useEffect, useRef } from "react";
import {
  AlertTriangle,
  BookmarkCheck,
  Download,
  FolderOpen,
  Headphones,
  Mic,
  Moon,
  NotebookPen,
  Pause,
  Play,
  Settings,
  Sun,
} from "lucide-react";
import {
  AppSettings,
  AudioDeviceInfo,
  TelemetryPayload,
  ThemeMode,
} from "../types/voxbuffer";
import {
  describeSignalLevel,
  formatClock,
  formatHotkeyLabel,
  formatMicVolumeLabel,
} from "../utils/format";

interface CompactConsoleProps {
  settings: AppSettings;
  telemetry: TelemetryPayload;
  devices: AudioDeviceInfo[];
  sessionsCount: number;
  micMonitoring: boolean;
  busyAction: boolean;
  availableUpdateVersion: string | null;
  updateProgressPct: number | null;
  installingUpdate: boolean;
  onSaveHighlight: () => void;
  onStartMeeting: () => void;
  onTogglePause: () => void;
  onChangeBufferMinutes: (minutes: number) => void;
  onSelectDevice: (deviceId: string | null) => void;
  onChangeGain: (gainDb: number) => void;
  onToggleMonitoring: () => void;
  onToggleTheme: (next: ThemeMode) => void;
  onOpenSaved: () => void;
  onOpenSettings: () => void;
  onInstallUpdate: () => void;
}

const BUFFER_PRESETS = [2, 5, 10, 15, 30];

export const CompactConsole: React.FC<CompactConsoleProps> = ({
  settings,
  telemetry,
  devices,
  sessionsCount,
  micMonitoring,
  busyAction,
  availableUpdateVersion,
  updateProgressPct,
  installingUpdate,
  onSaveHighlight,
  onStartMeeting,
  onTogglePause,
  onChangeBufferMinutes,
  onSelectDevice,
  onChangeGain,
  onToggleMonitoring,
  onToggleTheme,
  onOpenSaved,
  onOpenSettings,
  onInstallUpdate,
}) => {
  const isPaused = telemetry.state === "paused";
  const fillPct =
    telemetry.buffer_capacity_sec > 0
      ? Math.min(
          100,
          (telemetry.buffer_filled_sec / telemetry.buffer_capacity_sec) * 100
        )
      : 0;

  const signal = describeSignalLevel(
    telemetry.meter.peak_db,
    telemetry.meter.clipped,
    isPaused
  );
  const activeSegments = Math.round(
    Math.max(0, Math.min(16, ((telemetry.meter.peak_db + 48) / 48) * 16))
  );

  const canvasRef = useRef<HTMLCanvasElement | null>(null);

  useEffect(() => {
    const canvas = canvasRef.current;
    if (!canvas) return;
    const ctx = canvas.getContext("2d");
    if (!ctx) return;

    const dpr = Math.max(1, window.devicePixelRatio || 1);
    const cssWidth = canvas.clientWidth || 420;
    const cssHeight = canvas.clientHeight || 68;
    const targetW = Math.round(cssWidth * dpr);
    const targetH = Math.round(cssHeight * dpr);
    if (canvas.width !== targetW || canvas.height !== targetH) {
      canvas.width = targetW;
      canvas.height = targetH;
    }

    ctx.save();
    ctx.scale(dpr, dpr);
    ctx.clearRect(0, 0, cssWidth, cssHeight);

    const isLight = settings.theme === "light";
    const baselineColor = isLight
      ? "rgba(75, 85, 99, 0.45)"
      : "rgba(130, 142, 158, 0.52)";
    const waveColor = isPaused
      ? isLight
        ? "rgba(107, 114, 128, 0.35)"
        : "rgba(130, 142, 158, 0.35)"
      : isLight
      ? "rgba(55, 65, 81, 0.85)"
      : "rgba(148, 160, 176, 0.88)";
    const cursorColor = isLight
      ? "rgba(17, 24, 39, 0.7)"
      : "rgba(241, 245, 249, 0.85)";

    const midY = cssHeight / 2;
    const maxHalfH = Math.max(4, midY - 5);

    // Continuous center baseline across the full buffer width (like SavedRecordingsView)
    ctx.fillStyle = baselineColor;
    ctx.fillRect(0, Math.round(midY - 1), cssWidth, 2);

    const TOTAL_COLS = 420;
    const peaks = telemetry.live_peaks ?? [];
    const colCount = Math.min(peaks.length, TOTAL_COLS);

    if (colCount > 0) {
      ctx.fillStyle = waveColor;
      const stepX = cssWidth / TOTAL_COLS;
      const barW = Math.max(1, stepX * 0.82);

      for (let i = 0; i < colCount; i++) {
        const amp = Math.max(0, Math.min(1, peaks[i] ?? 0));
        if (amp < 0.004) continue;
        const halfH = Math.max(1, amp * maxHalfH);
        const x = i * stepX;
        ctx.fillRect(x, midY - halfH, barW, halfH * 2);
      }

      // Subtle vertical recording cursor while filling up
      if (colCount < TOTAL_COLS && !isPaused) {
        const cursorX = Math.min(cssWidth - 1.5, colCount * stepX);
        ctx.fillStyle = cursorColor;
        ctx.fillRect(cursorX, 4, 1.5, cssHeight - 8);
      }
    }

    ctx.restore();
  }, [telemetry.live_peaks, isPaused, settings.theme]);

  return (
    <div className="fraps-shell">
      {/* Compact Header */}
      <header className="fraps-header">
        <div className="fraps-brand-group">
          <svg width="20" height="20" viewBox="0 0 24 24" fill="none" aria-hidden="true">
            <rect
              x="1"
              y="1"
              width="22"
              height="22"
              rx="6"
              fill="var(--bg-inset)"
              stroke="var(--border-strong)"
              strokeWidth="1.2"
            />
            <rect x="5" y="9" width="2.2" height="6" rx="1.1" fill="var(--text-secondary)" />
            <rect x="8.8" y="6.2" width="2.2" height="11.6" rx="1.1" fill="var(--accent-emerald)" />
            <rect x="12.6" y="4.5" width="2.2" height="15" rx="1.1" fill="var(--accent-amber)" />
            <rect x="16.4" y="8" width="2.2" height="8" rx="1.1" fill="var(--text-secondary)" />
          </svg>
          <span className="fraps-title">VoxBuffer</span>
          <span className={`status-pill compact ${telemetry.state}`}>
            <span className="status-dot" />
            {isPaused ? "Pausado" : "Pronto"}
          </span>
        </div>

        <div className="fraps-header-actions">
          {availableUpdateVersion && (
            <button
              type="button"
              className="icon-btn update-chip"
              disabled={installingUpdate}
              onClick={onInstallUpdate}
              title={`Atualizar para v${availableUpdateVersion}`}
            >
              <Download size={12} />
              <span>
                {installingUpdate
                  ? updateProgressPct !== null
                    ? `${updateProgressPct}%`
                    : "..."
                  : `v${availableUpdateVersion}`}
              </span>
            </button>
          )}

          <button
            type="button"
            className="icon-btn"
            onClick={onOpenSaved}
            title="Ver Highlights e Reuniões salvas"
          >
            <FolderOpen size={13} />
            <span>Salvos</span>
            {sessionsCount > 0 && (
              <span className="count-pill mono">{sessionsCount}</span>
            )}
          </button>

          <button
            type="button"
            className="icon-btn icon-only"
            aria-label="Alternar tema"
            onClick={() =>
              onToggleTheme(settings.theme === "dark" ? "light" : "dark")
            }
          >
            {settings.theme === "dark" ? <Sun size={14} /> : <Moon size={14} />}
          </button>

          <button
            type="button"
            className="icon-btn icon-only"
            aria-label="Configurações"
            title="Configurações"
            onClick={onOpenSettings}
          >
            <Settings size={14} />
          </button>
        </div>
      </header>

      <main className="fraps-body">
        {telemetry.mic_error && (
          <div className="mic-alert">
            <AlertTriangle size={14} />
            <span>{telemetry.mic_error}</span>
          </div>
        )}

        {/* Primary Dual Action Deck */}
        <div className="fraps-actions">
          <button
            type="button"
            className="action-card-btn highlight-action fraps-btn"
            disabled={busyAction || telemetry.buffer_filled_sec < 0.5}
            onClick={onSaveHighlight}
          >
            <div className="action-card-left">
              <div className="action-icon-box">
                <BookmarkCheck size={19} />
              </div>
              <div>
                <div className="action-label">Salvar Highlight</div>
                <div className="action-desc">
                  Salva os últimos {settings.buffer_minutes} min e inicia outro
                </div>
              </div>
            </div>
            <span className="kbd-badge">
              {formatHotkeyLabel(settings.hotkeys.save_buffer)}
            </span>
          </button>

          <button
            type="button"
            className="action-card-btn continuous-start fraps-btn"
            disabled={busyAction}
            onClick={onStartMeeting}
          >
            <div className="action-card-left">
              <div className="action-icon-box">
                <NotebookPen size={19} />
              </div>
              <div>
                <div className="action-label">Modo Reunião</div>
                <div className="action-desc">
                  Aproveita o áudio recente e abre o bloco de notas da ata
                </div>
              </div>
            </div>
            <span className="kbd-badge">
              {formatHotkeyLabel(settings.hotkeys.toggle_continuous_recording)}
            </span>
          </button>
        </div>

        {/* Buffer Time Strip */}
        <div className="fraps-card">
          <div className="fraps-strip-top">
            <span className="fraps-strip-label">
              {isPaused ? (
                "Microfone pausado"
              ) : (
                <>
                  Últimos <strong>{settings.buffer_minutes} min</strong> prontos
                </>
              )}
            </span>
            <span className="mono fraps-timer">
              {formatClock(telemetry.buffer_filled_sec)} /{" "}
              {formatClock(telemetry.buffer_capacity_sec)}
            </span>
          </div>

          <div
            className={`buffer-waveform ${isPaused ? "paused" : ""}`}
            aria-label="Gráfico de ondas de áudio do buffer atual"
            title={`Mostra exatamente os últimos ${settings.buffer_minutes} min mantidos no buffer`}
          >
            <canvas ref={canvasRef} className="buffer-waveform-canvas" />
          </div>

          <div className="buffer-waveform-axis mono">
            {(() => {
              const totalMin = settings.buffer_minutes;
              const halfMin = totalMin / 2;
              const halfLabel = Number.isInteger(halfMin)
                ? `${halfMin}m`
                : `${halfMin.toFixed(1).replace(".", ",")}m`;
              if (fillPct >= 99) {
                return (
                  <>
                    <span>-{totalMin}m</span>
                    <span>-{halfLabel}</span>
                    <span>Agora</span>
                  </>
                );
              }
              return (
                <>
                  <span>Início</span>
                  <span>{halfLabel}</span>
                  <span>{totalMin}m</span>
                </>
              );
            })()}
          </div>

          <div className="fraps-strip-bottom">
            <div className="preset-group" title="Quantos minutos manter prontos">
              {BUFFER_PRESETS.map((min) => (
                <button
                  key={min}
                  type="button"
                  className={`preset-btn ${
                    settings.buffer_minutes === min ? "active" : ""
                  }`}
                  onClick={() => onChangeBufferMinutes(min)}
                >
                  {min}m
                </button>
              ))}
            </div>

            <button
              type="button"
              className="icon-btn"
              style={{ height: "26px", fontSize: "11.5px", padding: "0 9px" }}
              onClick={onTogglePause}
            >
              {isPaused ? <Play size={12} /> : <Pause size={12} />}
              <span>{isPaused ? "Retomar" : "Pausar"}</span>
            </button>
          </div>
        </div>

        {/* Quick Mic & Live Listen Strip */}
        <div className="fraps-card">
          <div className="fraps-mic-row">
            <div className="mic-picker fraps-mic-select">
              <Mic size={13} color="var(--text-secondary)" />
              <select
                aria-label="Microfone"
                value={settings.selected_device_id ?? "__default__"}
                onChange={(e) =>
                  onSelectDevice(
                    e.target.value === "__default__" ? null : e.target.value
                  )
                }
              >
                <option value="__default__">
                  Padrão do Windows
                  {devices.find((d) => d.is_default)
                    ? ` (${devices.find((d) => d.is_default)!.name})`
                    : ""}
                </option>
                {devices.map((d) => (
                  <option key={d.id} value={d.id}>
                    {d.name}
                  </option>
                ))}
              </select>
            </div>

            <button
              type="button"
              className={`icon-btn monitor-btn ${micMonitoring ? "active" : ""}`}
              onClick={onToggleMonitoring}
              title="Escute sua voz em tempo real para calibrar o volume (use fones para evitar microfonia)"
            >
              <Headphones size={13} />
              <span>{micMonitoring ? "Ouvindo" : "Ouvir"}</span>
            </button>
          </div>

          <div className="fraps-vol-row">
            <span className="fraps-vol-label">Volume</span>
            <input
              type="range"
              className="gain-slider"
              style={{ flex: 1 }}
              aria-label="Volume do microfone"
              min={-12}
              max={30}
              step={0.5}
              value={settings.gain_db}
              onChange={(e) => onChangeGain(parseFloat(e.target.value))}
            />
            <span className="mono fraps-vol-val">
              {formatMicVolumeLabel(settings.gain_db)}
            </span>
          </div>

          <div className="fraps-vu-row">
            <div className="vu-bars compact-vu" aria-label="Nível da voz">
              {Array.from({ length: 16 }).map((_, idx) => {
                const on = !isPaused && idx < activeSegments;
                const cls = !on
                  ? "vu-seg"
                  : idx >= 14
                  ? "vu-seg on-red"
                  : idx >= 11
                  ? "vu-seg on-amber"
                  : "vu-seg on-green";
                return <div key={idx} className={cls} />;
              })}
            </div>
            <span className={`signal-tag ${signal.tone}`}>{signal.label}</span>
          </div>

          {micMonitoring && (
            <div className="monitor-hint">
              Retorno ligado — use fones de ouvido para evitar microfonia.
            </div>
          )}
        </div>
      </main>
    </div>
  );
};
