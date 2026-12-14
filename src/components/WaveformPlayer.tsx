import React, { useEffect, useRef, useState } from "react";
import {
  ArrowLeft,
  Download,
  FolderOpen,
  Pause,
  Pencil,
  Play,
  RotateCcw,
  RotateCw,
  Volume2,
} from "lucide-react";
import { voxApi } from "../services/api";
import { RecordingSession } from "../types/voxbuffer";
import { formatClock, formatDateShort } from "../utils/format";

interface WaveformPlayerProps {
  session: RecordingSession;
  currentTime: number;
  seekRequest: { seq: number; time: number; autoPlay: boolean } | null;
  onTimeUpdate: (timeSec: number) => void;
  onRenameSession: (title: string) => void;
  onExportMarkdown: () => void;
  onBackToLive: () => void;
}

const SPEEDS = [0.75, 1, 1.25, 1.5, 2];

export const WaveformPlayer: React.FC<WaveformPlayerProps> = ({
  session,
  currentTime,
  seekRequest,
  onTimeUpdate,
  onRenameSession,
  onExportMarkdown,
  onBackToLive,
}) => {
  const audioRef = useRef<HTMLAudioElement | null>(null);
  const canvasRef = useRef<HTMLCanvasElement | null>(null);

  const [isPlaying, setIsPlaying] = useState(false);
  const [audioDuration, setAudioDuration] = useState(session.duration_sec);
  const [speed, setSpeed] = useState(1);
  const [volume, setVolume] = useState(1);
  const [editingTitle, setEditingTitle] = useState(false);
  const [titleDraft, setTitleDraft] = useState(session.title);
  const [hoverInfo, setHoverInfo] = useState<{
    xPct: number;
    time: number;
    noteText?: string;
  } | null>(null);
  const [isScrubbing, setIsScrubbing] = useState(false);

  const audioUrl = voxApi.getSessionAudioUrl(session.id);
  const totalDuration = Math.max(0.1, audioDuration || session.duration_sec);

  // Reset player state when switching session
  useEffect(() => {
    setIsPlaying(false);
    setAudioDuration(session.duration_sec);
    setTitleDraft(session.title);
    setEditingTitle(false);
    onTimeUpdate(0);
    if (audioRef.current) {
      audioRef.current.pause();
      audioRef.current.currentTime = 0;
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [session.id]);

  useEffect(() => {
    setTitleDraft(session.title);
  }, [session.title]);

  // External seek requests (e.g. clicking a note timestamp)
  useEffect(() => {
    if (!seekRequest || !audioRef.current) return;
    const target = Math.max(0, Math.min(totalDuration, seekRequest.time));
    audioRef.current.currentTime = target;
    onTimeUpdate(target);
    if (seekRequest.autoPlay) {
      void audioRef.current.play().catch(() => {});
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [seekRequest?.seq]);

  // Sync speed & volume
  useEffect(() => {
    if (audioRef.current) {
      audioRef.current.playbackRate = speed;
    }
  }, [speed]);

  useEffect(() => {
    if (audioRef.current) {
      audioRef.current.volume = volume;
    }
  }, [volume]);

  // Spacebar toggles play/pause when not typing in inputs
  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.code !== "Space") return;
      const tag = (e.target as HTMLElement | null)?.tagName?.toLowerCase();
      if (
        tag === "input" ||
        tag === "textarea" ||
        tag === "select" ||
        tag === "button"
      ) {
        return;
      }
      e.preventDefault();
      togglePlayPause();
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  });

  const togglePlayPause = () => {
    const el = audioRef.current;
    if (!el) return;
    if (el.paused) {
      void el.play().catch(() => {});
    } else {
      el.pause();
    }
  };

  const seekTo = (sec: number, autoPlay = false) => {
    const el = audioRef.current;
    const clamped = Math.max(0, Math.min(totalDuration, sec));
    onTimeUpdate(clamped);
    if (el) {
      el.currentTime = clamped;
      if (autoPlay) {
        void el.play().catch(() => {});
      }
    }
  };

  // Draw waveform canvas with transition line + note markers + playhead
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

    const style = getComputedStyle(document.documentElement);
    const playedColor =
      style.getPropertyValue("--accent-emerald").trim() || "#10b981";
    const unplayedColor =
      style.getPropertyValue("--text-muted").trim() || "#6e7683";
    const amberColor =
      style.getPropertyValue("--accent-amber").trim() || "#f59e0b";
    const playheadColor =
      style.getPropertyValue("--text-primary").trim() || "#f1f3f5";

    const peaks =
      session.waveform_peaks.length > 0
        ? session.waveform_peaks
        : Array.from({ length: 120 }, () => 0.25);
    const progressRatio = Math.max(0, Math.min(1, currentTime / totalDuration));

    const step = w / peaks.length;
    const barW = Math.max(1.5 * dpr, step * 0.65);
    const midY = h * 0.54;

    for (let i = 0; i < peaks.length; i++) {
      const ratio = i / peaks.length;
      ctx.fillStyle = ratio <= progressRatio ? playedColor : unplayedColor;
      ctx.globalAlpha = ratio <= progressRatio ? 0.92 : 0.42;
      const amp = Math.max(0.06, peaks[i]);
      const barH = Math.max(3 * dpr, amp * (h * 0.68));
      const x = i * step + (step - barW) * 0.5;
      const y = midY - barH * 0.5;
      ctx.beginPath();
      ctx.roundRect(x, y, barW, barH, barW * 0.4);
      ctx.fill();
    }
    ctx.globalAlpha = 1;

    // Continuous recording transition marker
    if (
      session.trigger_offset_sec !== null &&
      session.trigger_offset_sec > 0 &&
      session.trigger_offset_sec < totalDuration
    ) {
      const tx = (session.trigger_offset_sec / totalDuration) * w;
      ctx.save();
      ctx.strokeStyle = amberColor;
      ctx.lineWidth = 1.5 * dpr;
      ctx.setLineDash([4 * dpr, 3 * dpr]);
      ctx.beginPath();
      ctx.moveTo(tx, 0);
      ctx.lineTo(tx, h);
      ctx.stroke();

      ctx.setLineDash([]);
      ctx.fillStyle = amberColor;
      ctx.font = `600 ${Math.round(10 * dpr)}px Inter, sans-serif`;
      const label = "Início contínuo";
      const labelX = Math.min(w - 86 * dpr, tx + 5 * dpr);
      ctx.fillText(label, labelX, 13 * dpr);
      ctx.restore();
    }

    // Timestamped note pins
    for (const note of session.notes) {
      const nx = (note.timestamp_sec / totalDuration) * w;
      ctx.strokeStyle = amberColor;
      ctx.lineWidth = 1.2 * dpr;
      ctx.globalAlpha = 0.75;
      ctx.beginPath();
      ctx.moveTo(nx, 16 * dpr);
      ctx.lineTo(nx, h);
      ctx.stroke();
      ctx.globalAlpha = 1;

      ctx.fillStyle = amberColor;
      ctx.beginPath();
      ctx.arc(nx, 12 * dpr, 4 * dpr, 0, Math.PI * 2);
      ctx.fill();
    }

    // Playhead needle
    const px = progressRatio * w;
    ctx.strokeStyle = playheadColor;
    ctx.lineWidth = 2 * dpr;
    ctx.beginPath();
    ctx.moveTo(px, 0);
    ctx.lineTo(px, h);
    ctx.stroke();
  }, [session, currentTime, totalDuration]);

  const computeTimeFromPointer = (clientX: number): { time: number; pct: number } => {
    const rect = canvasRef.current?.getBoundingClientRect();
    if (!rect || rect.width === 0) return { time: 0, pct: 0 };
    const pct = Math.max(0, Math.min(1, (clientX - rect.left) / rect.width));
    return { time: pct * totalDuration, pct };
  };

  const commitTitle = () => {
    setEditingTitle(false);
    const trimmed = titleDraft.trim();
    if (trimmed && trimmed !== session.title) {
      onRenameSession(trimmed);
    } else {
      setTitleDraft(session.title);
    }
  };

  return (
    <section className="stage-upper">
      <audio
        ref={audioRef}
        src={audioUrl}
        preload="metadata"
        onLoadedMetadata={(e) => {
          const d = e.currentTarget.duration;
          if (Number.isFinite(d) && d > 0) {
            setAudioDuration(d);
          }
        }}
        onTimeUpdate={(e) => {
          if (!isScrubbing) {
            onTimeUpdate(e.currentTarget.currentTime);
          }
        }}
        onPlay={() => setIsPlaying(true)}
        onPause={() => setIsPlaying(false)}
        onEnded={() => setIsPlaying(false)}
      />

      <div className="player-card">
        <div className="player-header">
          <div className="player-title-wrap">
            <div className="player-title-row">
              {editingTitle ? (
                <input
                  type="text"
                  className="player-title-input"
                  value={titleDraft}
                  autoFocus
                  onChange={(e) => setTitleDraft(e.target.value)}
                  onBlur={commitTitle}
                  onKeyDown={(e) => {
                    if (e.key === "Enter") commitTitle();
                    if (e.key === "Escape") {
                      setTitleDraft(session.title);
                      setEditingTitle(false);
                    }
                  }}
                />
              ) : (
                <button
                  type="button"
                  className="player-title-btn"
                  onClick={() => setEditingTitle(true)}
                  title="Clique para renomear esta gravação"
                >
                  <span>{session.title}</span>
                  <Pencil size={13} color="var(--text-muted)" />
                </button>
              )}
            </div>

            <div className="player-meta">
              <span className={`mode-badge ${session.mode}`}>
                {session.mode === "buffer_only"
                  ? "Highlight (Buffer)"
                  : "Buffer + Contínua"}
              </span>
              <span>{formatDateShort(session.created_at)}</span>
              <span>·</span>
              <span className="mono">{formatClock(totalDuration)}</span>
              <span>·</span>
              <span className="mono">
                {Math.round(session.sample_rate / 1000)} kHz
              </span>
              {session.trigger_offset_sec !== null && (
                <>
                  <span>·</span>
                  <span style={{ color: "var(--accent-amber)" }}>
                    Transição em{" "}
                    <span className="mono">
                      {formatClock(session.trigger_offset_sec)}
                    </span>
                  </span>
                </>
              )}
            </div>
          </div>

          <div className="player-actions">
            <button
              type="button"
              className="icon-btn"
              onClick={onExportMarkdown}
              title="Exportar notas com timestamps para Markdown (.md)"
            >
              <Download size={14} />
              <span>Exportar .md</span>
            </button>

            <button
              type="button"
              className="icon-btn"
              onClick={() => void voxApi.openSessionFolder(session.id)}
              title="Abrir pasta com o arquivo WAV no Explorer"
            >
              <FolderOpen size={14} />
              <span>Pasta</span>
            </button>

            <button
              type="button"
              className="icon-btn"
              onClick={onBackToLive}
              title="Voltar para a visualização do buffer ao vivo"
            >
              <ArrowLeft size={14} />
              <span>Ao Vivo</span>
            </button>
          </div>
        </div>

        <div
          className="waveform-scrubber-wrap"
          onPointerDown={(e) => {
            setIsScrubbing(true);
            e.currentTarget.setPointerCapture(e.pointerId);
            const { time } = computeTimeFromPointer(e.clientX);
            seekTo(time, false);
          }}
          onPointerMove={(e) => {
            const { time, pct } = computeTimeFromPointer(e.clientX);
            const nearNote = session.notes.find(
              (n) => Math.abs(n.timestamp_sec - time) <= totalDuration * 0.018
            );
            setHoverInfo({
              xPct: pct * 100,
              time,
              noteText: nearNote?.text,
            });
            if (isScrubbing) {
              seekTo(time, false);
            }
          }}
          onPointerUp={(e) => {
            if (isScrubbing) {
              setIsScrubbing(false);
              const { time } = computeTimeFromPointer(e.clientX);
              seekTo(time, false);
            }
          }}
          onPointerLeave={() => setHoverInfo(null)}
        >
          <canvas ref={canvasRef} className="waveform-scrubber-canvas" />
          {hoverInfo && (
            <div
              className="waveform-tooltip mono"
              style={{
                left: `${Math.max(8, Math.min(92, hoverInfo.xPct))}%`,
              }}
            >
              {formatClock(hoverInfo.time)}
              {hoverInfo.noteText
                ? ` · ${hoverInfo.noteText.slice(0, 34)}${
                    hoverInfo.noteText.length > 34 ? "…" : ""
                  }`
                : ""}
            </div>
          )}
        </div>

        <div className="transport-bar">
          <div className="transport-left">
            <button
              type="button"
              className="play-btn"
              onClick={togglePlayPause}
              aria-label={isPlaying ? "Pausar reprodução" : "Reproduzir gravação"}
              title="Reproduzir / Pausar (Espaço)"
            >
              {isPlaying ? (
                <Pause size={16} fill="currentColor" />
              ) : (
                <Play size={16} fill="currentColor" style={{ marginLeft: "2px" }} />
              )}
            </button>

            <button
              type="button"
              className="icon-btn"
              onClick={() => seekTo(currentTime - 5)}
              title="Voltar 5 segundos"
            >
              <RotateCcw size={13} />
              <span>5s</span>
            </button>

            <button
              type="button"
              className="icon-btn"
              onClick={() => seekTo(currentTime + 5)}
              title="Avançar 5 segundos"
            >
              <RotateCw size={13} />
              <span>5s</span>
            </button>

            <div className="time-readout mono">
              {formatClock(currentTime)} / {formatClock(totalDuration)}
            </div>
          </div>

          <div className="transport-right">
            <div className="preset-group" title="Velocidade de reprodução">
              {SPEEDS.map((sp) => (
                <button
                  key={sp}
                  type="button"
                  className={`preset-btn mono ${speed === sp ? "active" : ""}`}
                  onClick={() => setSpeed(sp)}
                >
                  {sp}x
                </button>
              ))}
            </div>

            <div className="volume-box" title="Volume do player">
              <Volume2 size={15} />
              <input
                type="range"
                className="volume-slider"
                min={0}
                max={1}
                step={0.05}
                value={volume}
                onChange={(e) => setVolume(parseFloat(e.target.value))}
                aria-label="Volume de reprodução"
              />
            </div>
          </div>
        </div>
      </div>
    </section>
  );
};
