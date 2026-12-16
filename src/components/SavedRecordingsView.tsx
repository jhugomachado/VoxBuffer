import React, { useMemo, useState } from "react";
import {
  ArrowLeft,
  Check,
  Clock,
  Copy,
  FileText,
  FolderOpen,
  Pencil,
  Plus,
  Search,
  Trash2,
  X,
} from "lucide-react";
import { voxApi } from "../services/api";
import { RecordingSession } from "../types/voxbuffer";
import { formatClock, formatDateShort } from "../utils/format";
import { WaveformPlayer } from "./WaveformPlayer";

interface SavedRecordingsViewProps {
  sessions: RecordingSession[];
  initialSessionId: string | null;
  onBackToCompact: () => void;
  onRenameSession: (sessionId: string, title: string) => void;
  onDeleteSession: (sessionId: string) => void;
  onExportMarkdown: (session: RecordingSession) => void;
  onAddSessionNote: (
    sessionId: string,
    timestampSec: number,
    text: string
  ) => Promise<void>;
  onUpdateSessionNote: (
    sessionId: string,
    noteId: string,
    text: string
  ) => Promise<void>;
  onDeleteSessionNote: (sessionId: string, noteId: string) => Promise<void>;
}

export const SavedRecordingsView: React.FC<SavedRecordingsViewProps> = ({
  sessions,
  initialSessionId,
  onBackToCompact,
  onRenameSession,
  onDeleteSession,
  onExportMarkdown,
  onAddSessionNote,
  onUpdateSessionNote,
  onDeleteSessionNote,
}) => {
  const [query, setQuery] = useState("");
  const [selectedId, setSelectedId] = useState<string | null>(
    initialSessionId ?? sessions[0]?.id ?? null
  );
  const [playerTimeSec, setPlayerTimeSec] = useState(0);
  const [seekRequest, setSeekRequest] = useState<{
    seq: number;
    time: number;
    autoPlay: boolean;
  } | null>(null);

  const [newNoteText, setNewNoteText] = useState("");
  const [editingId, setEditingId] = useState<string | null>(null);
  const [editDraft, setEditDraft] = useState("");
  const [copiedAta, setCopiedAta] = useState(false);

  const filtered = useMemo(() => {
    const q = query.trim().toLowerCase();
    if (!q) return sessions;
    return sessions.filter(
      (s) =>
        s.title.toLowerCase().includes(q) ||
        s.notes.some((n) => n.text.toLowerCase().includes(q))
    );
  }, [sessions, query]);

  const selectedSession =
    sessions.find((s) => s.id === selectedId) ?? filtered[0] ?? null;

  const activeNoteId = useMemo(() => {
    if (!selectedSession || selectedSession.mode !== "continuous") return null;
    let candidate: string | null = null;
    for (const n of selectedSession.notes) {
      if (n.timestamp_sec <= playerTimeSec + 0.4) {
        candidate = n.id;
      }
    }
    return candidate;
  }, [selectedSession, playerTimeSec]);

  const copyAta = () => {
    if (!selectedSession) return;
    const lines = [
      selectedSession.title,
      "",
      ...selectedSession.notes.map(
        (n) => `[${formatClock(n.timestamp_sec)}] ${n.text}`
      ),
    ];
    void navigator.clipboard?.writeText(lines.join("\n"));
    setCopiedAta(true);
    window.setTimeout(() => setCopiedAta(false), 2000);
  };

  return (
    <div className="saved-shell">
      <header className="meeting-topbar">
        <div className="meeting-topbar-left">
          <button
            type="button"
            className="icon-btn"
            onClick={onBackToCompact}
          >
            <ArrowLeft size={14} />
            <span>Voltar</span>
          </button>
          <span className="fraps-title">Gravações Salvas</span>
          <span className="count-pill mono">{sessions.length}</span>
        </div>

        <button
          type="button"
          className="icon-btn"
          onClick={() => void voxApi.openSessionFolder()}
        >
          <FolderOpen size={13} />
          <span>Abrir pasta de gravações</span>
        </button>
      </header>

      <div className="workspace">
        <aside className="sidebar">
          <div className="sidebar-top">
            <div className="search-box">
              <Search size={13} color="var(--text-muted)" />
              <input
                type="text"
                placeholder="Buscar gravações ou ata..."
                value={query}
                onChange={(e) => setQuery(e.target.value)}
              />
            </div>
          </div>

          <div className="sessions-list">
            {filtered.length === 0 ? (
              <div
                style={{
                  padding: "24px 12px",
                  textAlign: "center",
                  color: "var(--text-muted)",
                  fontSize: "12.5px",
                }}
              >
                Nenhuma gravação salva ainda.
              </div>
            ) : (
              filtered.map((s) => (
                <div
                  key={s.id}
                  role="button"
                  tabIndex={0}
                  className={`session-item ${
                    selectedSession?.id === s.id ? "active" : ""
                  }`}
                  onClick={() => {
                    setSelectedId(s.id);
                    setPlayerTimeSec(0);
                  }}
                  onKeyDown={(e) => {
                    if (e.key === "Enter" || e.key === " ") {
                      e.preventDefault();
                      setSelectedId(s.id);
                      setPlayerTimeSec(0);
                    }
                  }}
                >
                  <div className="session-item-top">
                    <span className="session-item-title" title={s.title}>
                      {s.title}
                    </span>
                    <button
                      type="button"
                      className="session-delete-btn"
                      title="Excluir gravação"
                      onClick={(e) => {
                        e.stopPropagation();
                        onDeleteSession(s.id);
                      }}
                    >
                      <Trash2 size={13} />
                    </button>
                  </div>
                  <div className="session-item-meta">
                    <span className={`mode-badge ${s.mode}`}>
                      {s.mode === "buffer_only" ? "Highlight" : "Reunião"}
                    </span>
                    <span className="mono">{formatClock(s.duration_sec)}</span>
                    <span>·</span>
                    <span>{formatDateShort(s.created_at)}</span>
                    {s.mode === "continuous" && s.notes.length > 0 && (
                      <span
                        style={{
                          marginLeft: "auto",
                          display: "inline-flex",
                          alignItems: "center",
                          gap: "3px",
                        }}
                      >
                        <FileText size={11} />
                        <span className="mono">{s.notes.length}</span>
                      </span>
                    )}
                  </div>
                </div>
              ))
            )}
          </div>
        </aside>

        <div className="main-pane">
          {!selectedSession ? (
            <div className="notes-empty" style={{ margin: "24px" }}>
              <strong>Nenhuma gravação selecionada</strong>
              <span>
                Salve um Highlight ou inicie o Modo Reunião para ouvir seus
                áudios aqui.
              </span>
            </div>
          ) : (
            <>
              <WaveformPlayer
                session={selectedSession}
                currentTime={playerTimeSec}
                seekRequest={seekRequest}
                onTimeUpdate={setPlayerTimeSec}
                onRenameSession={(title) =>
                  onRenameSession(selectedSession.id, title)
                }
                onExportMarkdown={() => onExportMarkdown(selectedSession)}
                onBackToLive={onBackToCompact}
              />

              {selectedSession.mode === "continuous" ? (
                <section className="notepad-section">
                  <div className="notepad-header">
                    <div className="notepad-title-row">
                      <h2 className="notepad-title">Ata da Reunião</h2>
                      <span className="notepad-hint">
                        Clique em qualquer tempo para ouvir o trecho exato
                      </span>
                    </div>
                    <button
                      type="button"
                      className="icon-btn"
                      onClick={copyAta}
                    >
                      {copiedAta ? (
                        <Check size={13} color="var(--accent-emerald)" />
                      ) : (
                        <Copy size={13} />
                      )}
                      <span>{copiedAta ? "Ata copiada" : "Copiar ata"}</span>
                    </button>
                  </div>

                  <div className="notes-list">
                    {selectedSession.notes.map((note) =>
                      note.is_marker ? (
                        <div key={note.id} className="ata-marker-row">
                          <button
                            type="button"
                            className="ata-marker-time mono clickable"
                            onClick={() =>
                              setSeekRequest((prev) => ({
                                seq: (prev?.seq ?? 0) + 1,
                                time: note.timestamp_sec,
                                autoPlay: true,
                              }))
                            }
                          >
                            {formatClock(note.timestamp_sec)}
                          </button>
                          <span className="ata-marker-line" />
                          <span className="ata-marker-text">{note.text}</span>
                          <span className="ata-marker-line" />
                        </div>
                      ) : (
                        <div
                          key={note.id}
                          className={`note-row ${
                            activeNoteId === note.id ? "active-playback" : ""
                          }`}
                        >
                          <button
                            type="button"
                            className="note-ts-btn mono clickable"
                            onClick={() =>
                              setSeekRequest((prev) => ({
                                seq: (prev?.seq ?? 0) + 1,
                                time: note.timestamp_sec,
                                autoPlay: true,
                              }))
                            }
                            title={`Ouvir a partir de ${formatClock(
                              note.timestamp_sec
                            )}`}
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
                                    void onUpdateSessionNote(
                                      selectedSession.id,
                                      note.id,
                                      editDraft
                                    );
                                    setEditingId(null);
                                  }
                                  if (e.key === "Escape") setEditingId(null);
                                }}
                              />
                              <button
                                type="button"
                                className="row-action-btn"
                                onClick={() => {
                                  void onUpdateSessionNote(
                                    selectedSession.id,
                                    note.id,
                                    editDraft
                                  );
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
                                title="Editar"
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
                                title="Excluir"
                                onClick={() =>
                                  void onDeleteSessionNote(
                                    selectedSession.id,
                                    note.id
                                  )
                                }
                              >
                                <Trash2 size={13} />
                              </button>
                            </div>
                          )}
                        </div>
                      )
                    )}
                  </div>

                  {/* Quick append note at current playback time */}
                  <div className="note-composer" style={{ padding: "6px 8px" }}>
                    <span className="anchor-tag mono" style={{ alignSelf: "center" }}>
                      {formatClock(playerTimeSec)}
                    </span>
                    <input
                      type="text"
                      className="field-input"
                      style={{
                        flex: 1,
                        border: "none",
                        background: "transparent",
                      }}
                      placeholder="Adicionar nova observação neste ponto do áudio..."
                      value={newNoteText}
                      onChange={(e) => setNewNoteText(e.target.value)}
                      onKeyDown={(e) => {
                        if (e.key === "Enter" && newNoteText.trim()) {
                          void onAddSessionNote(
                            selectedSession.id,
                            playerTimeSec,
                            newNoteText.trim()
                          );
                          setNewNoteText("");
                        }
                      }}
                    />
                    <button
                      type="button"
                      className="note-submit-btn"
                      style={{ height: "30px", padding: "0 10px" }}
                      disabled={!newNoteText.trim()}
                      onClick={() => {
                        if (!newNoteText.trim()) return;
                        void onAddSessionNote(
                          selectedSession.id,
                          playerTimeSec,
                          newNoteText.trim()
                        );
                        setNewNoteText("");
                      }}
                    >
                      <Plus size={14} />
                      <span>Adicionar</span>
                    </button>
                  </div>
                </section>
              ) : (
                <section className="highlight-file-info">
                  <div className="highlight-info-card">
                    <div>
                      <div className="field-label">Arquivo do Highlight</div>
                      <div className="field-help mono" style={{ marginTop: "3px" }}>
                        {selectedSession.saved_path ?? selectedSession.audio_file}
                      </div>
                    </div>
                    <button
                      type="button"
                      className="icon-btn"
                      onClick={() => {
                        if (selectedSession.saved_path) {
                          void voxApi.revealFileInExplorer(
                            selectedSession.saved_path
                          );
                        } else {
                          void voxApi.openSessionFolder(selectedSession.id);
                        }
                      }}
                    >
                      <FolderOpen size={14} />
                      <span>Abrir local do arquivo</span>
                    </button>
                  </div>
                </section>
              )}
            </>
          )}
        </div>
      </div>
    </div>
  );
};
