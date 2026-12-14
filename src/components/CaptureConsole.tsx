import React, { useEffect, useRef } from "react";
import {
  AlertTriangle,
  BookmarkCheck,
  Pause,
  Play,
  Radio,
  Square,
} from "lucide-react";
import { AppSettings, TelemetryPayload } from "../types/voxbuffer";
import {
  estimateBufferRamMb,
  formatClock,
  formatDb,
} from "../utils/format";

interface CaptureConsoleProps {
  settings: AppSettings;
  telemetry: TelemetryPayload;
  busyAction: boolean;
  onSaveBufferOnly: () => void;
  onStartContinuous: () => void;
  onStopContinuous: () => void;
  onTogglePause: () => void;
  onChangeBufferMinutes: (minutes: number) => void;
}

const BUFFER_PRESETS = [2, 5, 10, 15, 30];

export const CaptureConsole: React.FC<CaptureConsoleProps> = ({
  settings,
  telemetry,
  busyAction,
  onSaveBufferOnly,
  onStartContinuous,
  onStopContinuous,
  onTogglePause,
  onChangeBufferMinutes,
}) => {
  const canvasRef = useRef<HTMLCanvasElement | null>(null);

  const isPaused = telemetry.state === "paused";
  const isContinuous = telemetry.state === "continuous_recording";

  const fillPct =
    telemetry.buffer_capacity_sec > 0
      ? Math.min(
          100,
          (telemetry.buffer_filled_sec / telemetry.buffer_capacity_sec) * 100
        )
      : 0;

  // Render live scrolling waveform bars
  useEffect(() => {
    const canvas = canvasRef.current;
    if (!canvas) return;
    const rect = canvas.getBoundingClientRect();
    if (rect.width === 0 || rect.height === 0) return;

    const dpr = window.devicePixelRatio || 1;
    const w = Math.round(rect.width * dpr);
    const h = Math.round(rect.height * dpr);
    if (canvas.width !== w || canvas.height !== h) {
      canvas.width = w;
      canvas.height = h;
    }

    const ctx = canvas.getContext("2d");
    if (!ctx) return;

    ctx.clearRect(0, 0, w, h);

    const peaks = telemetry.live_peaks;
    const count = peaks.length || 1;
    const step = w / count;
    const barW = Math.max(2 * dpr, step * 0.62);
    const midY = h / 2;

    const style = getComputedStyle(document.documentElement);
    const barColor = isPaused
      ? style.getPropertyValue("--text-muted").trim() || "#6e7683"
      : isContinuous
      ? style.getPropertyValue("--accent-red").trim() || "#ef4444"
      : style.getPropertyValue("--accent-emerald").trim() || "#10b981";
    const midLineColor =
      style.getPropertyValue("--border-subtle").trim() || "rgba(255,255,255,0.08)";

    ctx.strokeStyle = midLineColor;
    ctx.lineWidth = dpr;
    ctx.beginPath();
    ctx.moveTo(0, midY);
    ctx.lineTo(w, midY);
    ctx.stroke();

    ctx.fillStyle = barColor;
    for (let i = 0; i < peaks.length; i++) {
      const amp = isPaused ? 0.04 : Math.max(0.05, peaks[i]);
      const barH = Math.max(3 * dpr, amp * (h * 0.84));
      const x = i * step + (step - barW) * 0.5;
      const y = midY - barH * 0.5;
      ctx.beginPath();
      ctx.roundRect(x, y, barW, barH, barW * 0.4);
      ctx.fill();
    }
  }, [telemetry.live_peaks, isPaused, isContinuous, settings.theme]);

  // 20-segment VU meter normalized across -48 dBFS .. 0 dBFS
  const activeSegments = Math.round(
    Math.max(0, Math.min(20, ((telemetry.meter.peak_db + 48) / 48) * 20))
  );

  return (
    <section className="stage-upper">
      {telemetry.mic_error && (
        <div className="mic-alert">
          <AlertTriangle size={16} />
          <span>{telemetry.mic_error}</span>
        </div>
      )}

      <div className="live-scope-panel">
        <div className="scope-header">
          <div className="scope-title-group">
            <div>
              <h1 className="scope-heading">
                {isContinuous
                  ? "Gravação Contínua em Andamento"
                  : isPaused
                  ? "Microfone Pausado"
                  : "Escuta Contínua em Buffer"}
              </h1>
              <div className="scope-sub">
                {telemetry.active_device_name
                  ? `${telemetry.active_device_name} · ${(
                      telemetry.sample_rate / 1000
                    ).toFixed(1)} kHz mono`
                  : "Aguardando dispositivo de entrada"}
              </div>
            </div>
          </div>

          <div className="meter-badges">
            {settings.high_pass_filter && (
              <span className="dsp-chip" title="Filtro passa-alta 80 Hz reduz ruído de mesa e ar">
                HPF 80 Hz
              </span>
            )}
            <span
              className={`dsp-chip ${
                telemetry.meter.clipped
                  ? "active-clip"
                  : telemetry.meter.limiter_active
                  ? "active-warn"
                  : ""
              }`}
            >
              {telemetry.meter.clipped
                ? "CLIPANDO"
                : telemetry.meter.limiter_active
                ? "Limiter Ativo"
                : settings.soft_limiter
                ? "Limiter Protegido"
                : "Sem Limiter"}
            </span>
          </div>
        </div>

        <div className="canvas-row">
          <div className="live-waveform-box">
            <canvas ref={canvasRef} className="live-waveform-canvas" />
          </div>

          <div className="vu-panel">
            <div className="vu-top">
              <span>Nível de Entrada</span>
              <span className="mono">{formatDb(telemetry.meter.peak_db)}</span>
            </div>

            <div className="vu-bars" aria-label="Medidor de volume VU">
              {Array.from({ length: 20 }).map((_, idx) => {
                const on = !isPaused && idx < activeSegments;
                const cls = !on
                  ? "vu-seg"
                  : idx >= 18
                  ? "vu-seg on-red"
                  : idx >= 14
                  ? "vu-seg on-amber"
                  : "vu-seg on-green";
                return <div key={idx} className={cls} />;
              })}
            </div>

            <div className="vu-scale mono">
              <span>-48</span>
              <span>-24</span>
              <span>-12</span>
              <span>0 dB</span>
            </div>
          </div>
        </div>

        <div className="buffer-bar-row">
          <div className="buffer-progress-wrap">
            <div className="buffer-progress-labels">
              <span>
                {isContinuous ? (
                  <>
                    Buffer prévio preservado +{" "}
                    <strong className="mono" style={{ color: "var(--accent-red)" }}>
                      +{formatClock(telemetry.continuous_elapsed_sec)}
                    </strong>{" "}
                    gravados para frente
                  </>
                ) : (
                  <>
                    Janela em memória:{" "}
                    <strong className="mono">
                      {formatClock(telemetry.buffer_filled_sec)}
                    </strong>{" "}
                    /{" "}
                    <span className="mono">
                      {formatClock(telemetry.buffer_capacity_sec)}
                    </span>
                  </>
                )}
              </span>
              <span className="mono" style={{ color: "var(--text-muted)" }}>
                ~{estimateBufferRamMb(settings.buffer_minutes, telemetry.sample_rate)} MB RAM
              </span>
            </div>
            <div className="buffer-track">
              <div
                className={`buffer-fill ${
                  isContinuous ? "recording" : isPaused ? "paused" : ""
                }`}
                style={{ width: `${fillPct}%` }}
              />
            </div>
          </div>

          <div className="buffer-quick-controls">
            <div className="preset-group" title="Duração configurável do buffer circular">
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
              disabled={isContinuous}
              onClick={onTogglePause}
              title={
                isContinuous
                  ? "Não é possível pausar durante gravação contínua"
                  : isPaused
                  ? "Retomar captura do buffer"
                  : "Pausar captura do microfone"
              }
            >
              {isPaused ? <Play size={14} /> : <Pause size={14} />}
              <span>{isPaused ? "Retomar" : "Pausar"}</span>
            </button>
          </div>
        </div>
      </div>

      {/* Primary Dual Actions */}
      <div className="action-deck">
        <button
          type="button"
          className="action-card-btn highlight-action"
          disabled={busyAction || telemetry.buffer_filled_sec < 0.5}
          onClick={onSaveBufferOnly}
        >
          <div className="action-card-left">
            <div className="action-icon-box">
              <BookmarkCheck size={20} />
            </div>
            <div>
              <div className="action-label">Salvar Buffer</div>
              <div className="action-desc">
                Salva os últimos {settings.buffer_minutes} min sem parar a escuta
              </div>
            </div>
          </div>
          <span className="kbd-badge">{settings.hotkeys.save_buffer}</span>
        </button>

        {isContinuous ? (
          <button
            type="button"
            className="action-card-btn continuous-stop"
            disabled={busyAction}
            onClick={onStopContinuous}
          >
            <div className="action-card-left">
              <div className="action-icon-box">
                <Square size={18} fill="currentColor" />
              </div>
              <div>
                <div className="action-label">
                  <span>Parar Gravação</span>
                  <span className="mono" style={{ color: "var(--accent-red)" }}>
                    {formatClock(telemetry.continuous_elapsed_sec)}
                  </span>
                </div>
                <div className="action-desc">
                  Finaliza a gravação contínua e salva na lista de sessões
                </div>
              </div>
            </div>
            <span className="kbd-badge">
              {settings.hotkeys.toggle_continuous_recording}
            </span>
          </button>
        ) : (
          <button
            type="button"
            className="action-card-btn continuous-start"
            disabled={busyAction}
            onClick={onStartContinuous}
          >
            <div className="action-card-left">
              <div className="action-icon-box">
                <Radio size={20} />
              </div>
              <div>
                <div className="action-label">Salvar e Continuar</div>
                <div className="action-desc">
                  Salva o buffer e continua gravando daqui para frente
                </div>
              </div>
            </div>
            <span className="kbd-badge">
              {settings.hotkeys.toggle_continuous_recording}
            </span>
          </button>
        )}
      </div>
    </section>
  );
};
