import React, { useEffect, useMemo, useRef, useState } from "react";
import {
  Check,
  Clock,
  Pencil,
  Plus,
  Search,
  Trash2,
  X,
} from "lucide-react";
import { voxApi } from "../services/api";
import {
  DraftNoteStatus,
  EngineSnapshot,
  LiveAnchor,
  RecordingSession,
} from "../types/voxbuffer";
import { formatClock } from "../utils/format";

interface TimestampNotepadProps {
  mode: "live" | "saved";
  snapshot: EngineSnapshot;
  savedSession: RecordingSession | null;
  playerTimeSec: number;
  quickNoteTrigger: { seq: number; anchor: LiveAnchor } | null;
  onAddLiveNote: (
    text: string,
    anchorSample?: number,
    targetElapsedSec?: number
  ) => Promise<void>;
  onUpdateLiveNote: (noteId: string, text: string) => Promise<void>;
  onDeleteLiveNote: (noteId: string) => Promise<void>;
  onAddSessionNote: (timestampSec: number, text: string) => Promise<void>;
  onUpdateSessionNote: (noteId: string, text: string) => Promise<void>;
  onDeleteSessionNote: (noteId: string) => Promise<void>;
  onSeekTo: (timestampSec: number) => void;
}

export const TimestampNotepad: React.FC<TimestampNotepadProps> = ({
  mode,
  snapshot,
  savedSession,
  playerTimeSec,
  quickNoteTrigger,
  onAddLiveNote,
  onUpdateLiveNote,
  onDeleteLiveNote,
  onAddSessionNote,
  onUpdateSessionNote,
  onDeleteSessionNote,
  onSeekTo,
}) => {
  const inputRef = useRef<HTMLTextAreaElement | null>(null);
  const [noteText, setNoteText] = useState("");
  const [noteFilter, setNoteFilter] = useState("");

  // Locked timestamp anchor captured when typing starts (or via QuickNote hotkey)
  const [lockedSample, setLockedSample] = useState<number | null>(null);
  const [lockedContinuousSec, setLockedContinuousSec] = useState<number | null>(
    null
  );
  const [lockedSavedSec, setLockedSavedSec] = useState<number | null>(null);

  const [editingId, setEditingId] = useState<string | null>(null);
  const [editDraft, setEditDraft] = useState("");
  const [submitting, setSubmitting] = useState(false);

  const isContinuousLive =
    mode === "live" && snapshot.state === "continuous_recording";

  // Clear locks when switching context
  useEffect(() => {
    setLockedSample(null);
    setLockedContinuousSec(null);
    setLockedSavedSec(null);
    setEditingId(null);
  }, [mode, savedSession?.id, snapshot.state]);

  // Handle Ctrl+Alt+N Quick Note global shortcut
  useEffect(() => {
    if (!quickNoteTrigger) return;
    if (mode === "live") {
      setLockedSample(quickNoteTrigger.anchor.captured_at_sample);
      if (quickNoteTrigger.anchor.continuous_elapsed_sec !== null) {
        setLockedContinuousSec(quickNoteTrigger.anchor.continuous_elapsed_sec);
      }
    } else {
      setLockedSavedSec(playerTimeSec);
    }
    inputRef.current?.focus();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [quickNoteTrigger?.seq]);

  const lockCurrentAnchorIfUnset = async () => {
    if (mode === "saved") {
      if (lockedSavedSec === null) {
        setLockedSavedSec(playerTimeSec);
      }
      return;
    }

    if (isContinuousLive) {
      if (lockedContinuousSec === null) {
        setLockedContinuousSec(
          snapshot.active_session?.duration_sec ??
            snapshot.buffer_filled_sec + snapshot.continuous_elapsed_sec
        );
      }
      return;
    }

    if (lockedSample === null) {
      const anchor = await voxApi.captureLiveAnchor();
      setLockedSample(anchor.captured_at_sample);
    }
  };

  const refreshAnchorToNow = async () => {
    if (mode === "saved") {
      setLockedSavedSec(playerTimeSec);
      return;
    }
    const anchor = await voxApi.captureLiveAnchor();
    if (anchor.continuous_elapsed_sec !== null) {
      setLockedContinuousSec(anchor.continuous_elapsed_sec);
    } else {
      setLockedSample(anchor.captured_at_sample);
    }
  };

  const nudgeAnchorMinus5s = async () => {
    if (mode === "saved") {
      const base = lockedSavedSec ?? playerTimeSec;
      setLockedSavedSec(Math.max(0, base - 5));
      return;
    }
    if (isContinuousLive) {
      const base =
        lockedContinuousSec ??
        snapshot.active_session?.duration_sec ??
        snapshot.buffer_filled_sec + snapshot.continuous_elapsed_sec;
      setLockedContinuousSec(Math.max(0, base - 5));
      return;
    }
    const baseSample = lockedSample ?? snapshot.total_samples_written;
    const fiveSecSamples = snapshot.sample_rate * 5;
    setLockedSample(Math.max(0, baseSample - fiveSecSamples));
  };

  // Compute displayed anchor timestamp badge in composer
  const displayAnchorLabel = useMemo(() => {
    if (mode === "saved") {
      return formatClock(lockedSavedSec ?? playerTimeSec);
    }
    if (isContinuousLive) {
      const liveTotal =
        snapshot.active_session?.duration_sec ??
        snapshot.buffer_filled_sec + snapshot.continuous_elapsed_sec;
      return formatClock(lockedContinuousSec ?? liveTotal);
    }
    // In live buffer mode, show offset relative to current buffer start (or "Agora")
    const targetSample = lockedSample ?? snapshot.total_samples_written;
    const bufferStart = Math.max(
      0,
      snapshot.total_samples_written -
        Math.round(snapshot.buffer_filled_sec * snapshot.sample_rate)
    );
    const offsetSec = Math.max(
      0,
      (targetSample - bufferStart) / Math.max(8000, snapshot.sample_rate)
    );
    return formatClock(offsetSec);
  }, [
    mode,
    lockedSavedSec,
    playerTimeSec,
    isContinuousLive,
    lockedContinuousSec,
    lockedSample,
    snapshot,
  ]);

  const handleSubmit = async () => {
    const clean = noteText.trim();
    if (!clean || submitting) return;
    setSubmitting(true);
    try {
      if (mode === "saved") {
        await onAddSessionNote(lockedSavedSec ?? playerTimeSec, clean);
      } else if (isContinuousLive) {
        const liveTotal =
          snapshot.active_session?.duration_sec ??
          snapshot.buffer_filled_sec + snapshot.continuous_elapsed_sec;
        await onAddLiveNote(
          clean,
          undefined,
          lockedContinuousSec ?? liveTotal
        );
      } else {
        await onAddLiveNote(
          clean,
          lockedSample ?? snapshot.total_samples_written,
          undefined
        );
      }
      setNoteText("");
      setLockedSample(null);
      setLockedContinuousSec(null);
      setLockedSavedSec(null);
    } finally {
      setSubmitting(false);
    }
  };

  // Active playback note (saved session)
  const activeSavedNoteId = useMemo(() => {
    if (mode !== "saved" || !savedSession) return null;
    let candidate: string | null = null;
    for (const n of savedSession.notes) {
      if (n.timestamp_sec <= playerTimeSec + 0.4) {
        candidate = n.id;
      }
    }
    return candidate;
  }, [mode, savedSession, playerTimeSec]);

  const q = noteFilter.trim().toLowerCase();

  const savedOrActiveNotes = useMemo(() => {
    const list =
      mode === "saved"
        ? savedSession?.notes ?? []
        : isContinuousLive
        ? snapshot.active_session?.notes ?? []
        : [];
    if (!q) return list;
    return list.filter((n) => n.text.toLowerCase().includes(q));
  }, [mode, savedSession, isContinuousLive, snapshot.active_session, q]);

  const draftNotes: DraftNoteStatus[] = useMemo(() => {
    if (mode !== "live" || isContinuousLive) return [];
    if (!q) return snapshot.draft_notes;
    return snapshot.draft_notes.filter((n) => n.text.toLowerCase().includes(q));
  }, [mode, isContinuousLive, snapshot.draft_notes, q]);

  const totalCount =
    mode === "live" && !isContinuousLive
      ? snapshot.draft_notes.length
      : mode === "saved"
      ? savedSession?.notes.length ?? 0
      : snapshot.active_session?.notes.length ?? 0;

  return (
    <section className="notepad-section">
      <div className="notepad-header">
        <div className="notepad-title-row">
          <h2 className="notepad-title">
            Bloco de Notas com Timestamp{" "}
            <span className="mono" style={{ color: "var(--text-muted)" }}>
              ({totalCount})
            </span>
          </h2>
          <span className="notepad-hint">
            {mode === "saved"
              ? "Clique no timestamp para ouvir o trecho exato"
              : isContinuousLive
              ? "Notas vinculadas em tempo real à gravação contínua"
              : "Notas dentro da janela serão convertidas ao salvar o buffer"}
          </span>
        </div>

        <div className="notepad-tools">
          <div className="search-box" style={{ width: "210px" }}>
            <Search size={13} color="var(--text-muted)" />
            <input
              type="text"
              placeholder="Buscar nas notas..."
              value={noteFilter}
              onChange={(e) => setNoteFilter(e.target.value)}
              aria-label="Buscar nas notas"
            />
          </div>
        </div>
      </div>

      {/* Composer */}
      <div className="note-composer">
        <div className="anchor-cluster">
          <span
            className="anchor-tag mono"
            title="Timestamp travado ao começar a digitar"
          >
            <Clock size={12} />
            <span>{displayAnchorLabel}</span>
          </span>
          <div className="anchor-nudge-row">
            <button
              type="button"
              className="mini-btn mono"
              onClick={() => void nudgeAnchorMinus5s()}
              title="Recuar timestamp em 5 segundos"
            >
              -5s
            </button>
            <button
              type="button"
              className="mini-btn"
              onClick={() => void refreshAnchorToNow()}
              title="Atualizar timestamp para o instante atual"
            >
              Agora
            </button>
          </div>
        </div>

        <textarea
          ref={inputRef}
          className="note-textarea"
          rows={2}
          placeholder={
            mode === "saved"
              ? "Adicionar nota no instante atual do áudio... (Enter salva)"
              : "Digite um ponto importante da reunião... O timestamp trava automaticamente (Enter salva)"
          }
          value={noteText}
          onFocus={() => void lockCurrentAnchorIfUnset()}
          onChange={(e) => {
            if (e.target.value.length > 0) {
              void lockCurrentAnchorIfUnset();
            } else {
              setLockedSample(null);
              setLockedContinuousSec(null);
              setLockedSavedSec(null);
            }
            setNoteText(e.target.value);
          }}
          onKeyDown={(e) => {
            if (e.key === "Enter" && !e.shiftKey) {
              e.preventDefault();
              void handleSubmit();
            }
          }}
        />

        <button
          type="button"
          className="note-submit-btn"
          disabled={!noteText.trim() || submitting}
          onClick={() => void handleSubmit()}
        >
          <Plus size={15} />
          <span>Adicionar</span>
        </button>
      </div>

      {/* Notes list */}
      <div className="notes-list">
        {mode === "live" && !isContinuousLive ? (
          draftNotes.length === 0 ? (
            <div className="notes-empty">
              <strong>Nenhuma nota no buffer atual</strong>
              <span>
                Ao começar a digitar acima, o VoxBuffer trava o momento exato no
                buffer. Ao clicar em Salvar Buffer ou Salvar e Continuar, todas
                as notas recentes vão junto com o áudio.
              </span>
            </div>
          ) : (
            draftNotes.map((note) => (
              <div
                key={note.id}
                className={`note-row ${note.in_buffer ? "" : "expired"}`}
              >
                <span
                  className={`note-ts-btn mono ${
                    note.in_buffer ? "" : "expired-tag"
                  }`}
                >
                  <Clock size={12} />
                  {note.in_buffer
                    ? formatClock(note.offset_from_buffer_start_sec)
                    : "Expirada"}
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
                          void onUpdateLiveNote(note.id, editDraft);
                          setEditingId(null);
                        }
                        if (e.key === "Escape") setEditingId(null);
                      }}
                    />
                    <button
                      type="button"
                      className="row-action-btn"
                      onClick={() => {
                        void onUpdateLiveNote(note.id, editDraft);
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
                  <div className="note-body">
                    <div>{note.text}</div>
                    <span className="note-sub-status mono">
                      {note.in_buffer
                        ? `No buffer · há ${formatClock(note.age_sec)}`
                        : `Fora da janela do buffer (há ${formatClock(
                            note.age_sec
                          )})`}
                    </span>
                  </div>
                )}

                {editingId !== note.id && (
                  <div className="note-row-actions">
                    <button
                      type="button"
                      className="row-action-btn"
                      title="Editar nota"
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
                      title="Remover nota"
                      onClick={() => void onDeleteLiveNote(note.id)}
                    >
                      <Trash2 size={13} />
                    </button>
                  </div>
                )}
              </div>
            ))
          )
        ) : savedOrActiveNotes.length === 0 ? (
          <div className="notes-empty">
            <strong>Nenhuma nota registrada nesta gravação</strong>
            <span>
              {mode === "saved"
                ? "Adicione notas vinculadas a qualquer segundo do áudio ou clique na waveform para navegar."
                : "Digite no campo acima para marcar decisões enquanto a reunião continua sendo gravada."}
            </span>
          </div>
        ) : (
          savedOrActiveNotes.map((note) => {
            const isActiveNote =
              mode === "saved" && activeSavedNoteId === note.id;
            return (
              <div
                key={note.id}
                className={`note-row ${isActiveNote ? "active-playback" : ""}`}
              >
                <button
                  type="button"
                  className={`note-ts-btn mono ${
                    mode === "saved" ? "clickable" : ""
                  }`}
                  onClick={() => {
                    if (mode === "saved") {
                      onSeekTo(note.timestamp_sec);
                    }
                  }}
                  title={
                    mode === "saved"
                      ? `Ouvir trecho a partir de ${formatClock(
                          note.timestamp_sec
                        )}`
                      : "Timestamp na gravação contínua"
                  }
                >
                  <Clock size={12} />
                  <span>{formatClock(note.timestamp_sec)}</span>
                </button>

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
                          if (mode === "saved") {
                            void onUpdateSessionNote(note.id, editDraft);
                          } else {
                            void onUpdateLiveNote(note.id, editDraft);
                          }
                          setEditingId(null);
                        }
                        if (e.key === "Escape") setEditingId(null);
                      }}
                    />
                    <button
                      type="button"
                      className="row-action-btn"
                      onClick={() => {
                        if (mode === "saved") {
                          void onUpdateSessionNote(note.id, editDraft);
                        } else {
                          void onUpdateLiveNote(note.id, editDraft);
                        }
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
                  <div className="note-body">{note.text}</div>
                )}

                {editingId !== note.id && (
                  <div className="note-row-actions">
                    <button
                      type="button"
                      className="row-action-btn"
                      title="Editar nota"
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
                      title="Remover nota"
                      onClick={() => {
                        if (mode === "saved") {
                          void onDeleteSessionNote(note.id);
                        } else {
                          void onDeleteLiveNote(note.id);
                        }
                      }}
                    >
                      <Trash2 size={13} />
                    </button>
                  </div>
                )}
              </div>
            );
          })
        )}
      </div>
    </section>
  );
};
