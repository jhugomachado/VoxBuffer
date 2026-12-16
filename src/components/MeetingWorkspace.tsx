import React, { useEffect, useRef, useState } from "react";
import {
  Check,
  Clock,
  Copy,
  Headphones,
  Pencil,
  Square,
  Trash2,
  X,
} from "lucide-react";
import {
  EngineSnapshot,
  LiveAnchor,
  TelemetryPayload,
} from "../types/voxbuffer";
import {
  describeSignalLevel,
  formatClock,
  formatMicVolumeLabel,
} from "../utils/format";

interface MeetingWorkspaceProps {
  snapshot: EngineSnapshot;
  telemetry: TelemetryPayload;
  gainDb: number;
  micMonitoring: boolean;
  busyAction: boolean;
  quickNoteTrigger: { seq: number; anchor: LiveAnchor } | null;
  onStopMeeting: () => void;
  onRenameMeeting: (title: string) => void;
  onChangeGain: (gainDb: number) => void;
  onAddNote: (text: string, targetElapsedSec: number) => Promise<void>;
  onUpdateNote: (noteId: string, text: string) => Promise<void>;
  onDeleteNote: (noteId: string) => Promise<void>;
  onToggleMonitoring: () => void;
}

export const MeetingWorkspace: React.FC<MeetingWorkspaceProps> = ({
  snapshot,
  telemetry,
  gainDb,
  micMonitoring,
  busyAction,
  quickNoteTrigger,
  onStopMeeting,
  onRenameMeeting,
  onChangeGain,
  onAddNote,
  onUpdateNote,
  onDeleteNote,
  onToggleMonitoring,
}) => {
  const session = snapshot.active_session;
  const inputRef = useRef<HTMLTextAreaElement | null>(null);
  const sheetEndRef = useRef<HTMLDivElement | null>(null);

  const [titleDraft, setTitleDraft] = useState(session?.title ?? "Reunião");
  const [editingTitle, setEditingTitle] = useState(false);

  const [lineText, setLineText] = useState("");
  const [lockedSec, setLockedSec] = useState<number | null>(null);
  const [submitting, setSubmitting] = useState(false);
  const [copied, setCopied] = useState(false);

  const [editingId, setEditingId] = useState<string | null>(null);
  const [editDraft, setEditDraft] = useState("");

  const liveTotalSec =
    (session?.trigger_offset_sec ?? 0) + telemetry.continuous_elapsed_sec;

  useEffect(() => {
    if (session?.title && !editingTitle) {
      setTitleDraft(session.title);
    }
  }, [session?.title, editingTitle]);

  useEffect(() => {
    inputRef.current?.focus();
  }, []);

  useEffect(() => {
    if (!quickNoteTrigger) return;
    if (quickNoteTrigger.anchor.continuous_elapsed_sec !== null) {
      setLockedSec(quickNoteTrigger.anchor.continuous_elapsed_sec);
    }
    inputRef.current?.focus();
  }, [quickNoteTrigger?.seq]);

  const handleSubmitLine = async () => {
    const clean = lineText.trim();
    if (!clean || submitting) return;
    setSubmitting(true);
    try {
      await onAddNote(clean, lockedSec ?? liveTotalSec);
      setLineText("");
      setLockedSec(null);
      window.setTimeout(() => {
        sheetEndRef.current?.scrollIntoView({ behavior: "smooth" });
        inputRef.current?.focus();
      }, 30);
    } finally {
      setSubmitting(false);
    }
  };

  const handleCopyAta = () => {
    if (!session) return;
    const lines = [
      session.title,
      "=".repeat(Math.min(48, session.title.length)),
      "",
      ...session.notes.map((n) => `[${formatClock(n.timestamp_sec)}] ${n.text}`),
    ];
    void navigator.clipboard?.writeText(lines.join("\n"));
    setCopied(true);
    window.setTimeout(() => setCopied(false), 2000);
  };

  const signal = describeSignalLevel(
    telemetry.meter.peak_db,
    telemetry.meter.clipped,
    false
  );

  const notes = session?.notes ?? [];

  return (
    <div className="meeting-shell">
      {/* Slim Meeting Top Bar */}
      <header className="meeting-topbar">
        <div className="meeting-topbar-left">
          <span className="status-pill continuous_recording">
            <span className="status-dot" />
            <span>Reunião</span>
            <span className="mono">{formatClock(liveTotalSec)}</span>
          </span>

          {editingTitle ? (
            <input
              type="text"
              className="meeting-title-input"
              value={titleDraft}
              autoFocus
              onChange={(e) => setTitleDraft(e.target.value)}
              onBlur={() => {
                setEditingTitle(false);
                if (titleDraft.trim()) onRenameMeeting(titleDraft.trim());
              }}
              onKeyDown={(e) => {
                if (e.key === "Enter") {
                  setEditingTitle(false);
                  if (titleDraft.trim()) onRenameMeeting(titleDraft.trim());
                }
                if (e.key === "Escape") {
                  setEditingTitle(false);
                  setTitleDraft(session?.title ?? "Reunião");
                }
              }}
            />
          ) : (
            <button
              type="button"
              className="meeting-title-btn"
              onClick={() => setEditingTitle(true)}
              title="Clique para dar um nome à reunião"
            >
              <span>{session?.title ?? "Reunião"}</span>
              <Pencil size={12} color="var(--text-muted)" />
            </button>
          )}
        </div>

        <div className="meeting-topbar-right">
          <div
            className="gain-inline"
            style={{ padding: "3px 8px", gap: "6px" }}
            title="Volume do microfone durante a reunião"
          >
            <span className="gain-inline-label" style={{ fontSize: "10.5px" }}>
              Vol
            </span>
            <input
              type="range"
              className="gain-slider"
              style={{ width: "74px" }}
              aria-label="Volume do microfone"
              min={-12}
              max={30}
              step={0.5}
              value={gainDb}
              onChange={(e) => onChangeGain(parseFloat(e.target.value))}
            />
            <span
              className="mono"
              style={{ fontSize: "11px", minWidth: "42px", textAlign: "right" }}
            >
              {formatMicVolumeLabel(gainDb)}
            </span>
          </div>

          <span className={`signal-tag ${signal.tone}`} title="Nível do microfone">
            {signal.label}
          </span>

          <button
            type="button"
            className={`icon-btn monitor-btn ${micMonitoring ? "active" : ""}`}
            onClick={onToggleMonitoring}
            title="Ouvir microfone em tempo real"
          >
            <Headphones size={13} />
          </button>

          <button
            type="button"
            className="icon-btn"
            onClick={handleCopyAta}
            title="Copiar texto da ata"
          >
            {copied ? <Check size={13} color="var(--accent-emerald)" /> : <Copy size={13} />}
            <span>{copied ? "Copiado" : "Copiar ata"}</span>
          </button>

          <button
            type="button"
            className="stop-meeting-btn"
            disabled={busyAction}
            onClick={onStopMeeting}
          >
            <Square size={12} fill="currentColor" />
            <span>Encerrar Reunião</span>
          </button>
        </div>
      </header>

      {/* Main Ata Notepad Area (~85% of window) */}
      <main className="ata-sheet">
        <div className="ata-entries">
          {notes.map((note) =>
            note.is_marker ? (
              <div key={note.id} className="ata-marker-row">
                <span className="ata-marker-time mono">
                  {formatClock(note.timestamp_sec)}
                </span>
                <span className="ata-marker-line" />
                <span className="ata-marker-text">{note.text}</span>
                <span className="ata-marker-line" />
              </div>
            ) : (
              <div key={note.id} className="ata-line-row">
                <span className="ata-line-time mono">
                  [{formatClock(note.timestamp_sec)}]
                </span>

                {editingId === note.id ? (
                  <div className="note-edit-wrap">
                    <input
                      type="text"
                      className="note-edit-input"
                      value={editDraft}
                      autoFocus
                      onChange={(e) => setEditDraft(e.target.value)}
                      onKeyDown={(e) => {
                        if (e.key === "Enter") {
                          void onUpdateNote(note.id, editDraft);
                          setEditingId(null);
                        }
                        if (e.key === "Escape") setEditingId(null);
                      }}
                    />
                    <button
                      type="button"
                      className="row-action-btn"
                      onClick={() => {
                        void onUpdateNote(note.id, editDraft);
                        setEditingId(null);
                      }}
                    >
                      <Check size={14} />
                    </button>
                    <button
                      type="button"
                      className="row-action-btn"
                      onClick={() => setEditingId(null)}
                    >
                      <X size={14} />
                    </button>
                  </div>
                ) : (
                  <div className="ata-line-text">{note.text}</div>
                )}

                {editingId !== note.id && (
                  <div className="note-row-actions">
                    <button
                      type="button"
                      className="row-action-btn"
                      title="Editar linha"
                      onClick={() => {
                        setEditingId(note.id);
                        setEditDraft(note.text);
                      }}
                    >
                      <Pencil size={13} />
                    </button>
                    <button
                      type="button"
                      className="row-action-btn danger"
                      title="Remover linha"
                      onClick={() => void onDeleteNote(note.id)}
                    >
                      <Trash2 size={13} />
                    </button>
                  </div>
                )}
              </div>
            )
          )}

          {/* Live writing line integrated seamlessly into the sheet */}
          <div className="ata-writer-row">
            <div className="ata-writer-gutter">
              <span className="ata-live-ts mono">
                <Clock size={11} />
                {formatClock(lockedSec ?? liveTotalSec)}
              </span>
              <div className="ata-gutter-btns">
                <button
                  type="button"
                  className="mini-btn mono"
                  title="Voltar o tempo desta anotação em 5 segundos"
                  onClick={() =>
                    setLockedSec(Math.max(0, (lockedSec ?? liveTotalSec) - 5))
                  }
                >
                  -5s
                </button>
                <button
                  type="button"
                  className="mini-btn"
                  title="Usar o tempo atual"
                  onClick={() => setLockedSec(liveTotalSec)}
                >
                  Agora
                </button>
              </div>
            </div>

            <textarea
              ref={inputRef}
              className="ata-textarea"
              placeholder="Escreva a ata da reunião livremente... Pressione Enter para registrar a linha com o tempo exato do áudio (Shift+Enter quebra linha)."
              value={lineText}
              onChange={(e) => {
                if (e.target.value.length > 0 && lockedSec === null) {
                  setLockedSec(liveTotalSec);
                } else if (e.target.value.length === 0) {
                  setLockedSec(null);
                }
                setLineText(e.target.value);
              }}
              onKeyDown={(e) => {
                if (e.key === "Enter" && !e.shiftKey) {
                  e.preventDefault();
                  void handleSubmitLine();
                }
              }}
            />
          </div>
          <div ref={sheetEndRef} />
        </div>
      </main>
    </div>
  );
};
