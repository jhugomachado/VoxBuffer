import React, { useMemo, useState } from "react";
import { Radio, Search, Trash2, FileText } from "lucide-react";
import { EngineStateKind, RecordingSession } from "../types/voxbuffer";
import { formatClock, formatDateShort } from "../utils/format";

interface SessionsSidebarProps {
  selectedView: "live" | string;
  engineState: EngineStateKind;
  bufferFilledSec: number;
  bufferCapacitySec: number;
  continuousElapsedSec: number;
  activeSessionId: string | null;
  sessions: RecordingSession[];
  onSelectLive: () => void;
  onSelectSession: (sessionId: string) => void;
  onDeleteSession: (sessionId: string) => void;
}

export const SessionsSidebar: React.FC<SessionsSidebarProps> = ({
  selectedView,
  engineState,
  bufferFilledSec,
  bufferCapacitySec,
  continuousElapsedSec,
  activeSessionId,
  sessions,
  onSelectLive,
  onSelectSession,
  onDeleteSession,
}) => {
  const [query, setQuery] = useState("");

  const filteredSessions = useMemo(() => {
    const q = query.trim().toLowerCase();
    return sessions
      .filter((s) => s.id !== activeSessionId)
      .filter((s) => {
        if (!q) return true;
        if (s.title.toLowerCase().includes(q)) return true;
        return s.notes.some((n) => n.text.toLowerCase().includes(q));
      });
  }, [sessions, activeSessionId, query]);

  const isLiveSelected = selectedView === "live";
  const isContinuous = engineState === "continuous_recording";

  return (
    <aside className="sidebar">
      <div className="sidebar-top">
        <button
          type="button"
          className={`live-nav-btn ${isLiveSelected ? "active" : ""} ${
            isContinuous ? "recording" : ""
          }`}
          onClick={onSelectLive}
        >
          <div>
            <div className="live-nav-title">
              <Radio
                size={15}
                color={
                  isContinuous
                    ? "var(--accent-red)"
                    : engineState === "paused"
                    ? "var(--text-muted)"
                    : "var(--accent-emerald)"
                }
              />
              <span>Ao Vivo (Buffer)</span>
            </div>
            <div className="live-nav-sub mono">
              {isContinuous
                ? `Gravando +${formatClock(continuousElapsedSec)}`
                : engineState === "paused"
                ? "Captura pausada"
                : `${formatClock(bufferFilledSec)} / ${formatClock(
                    bufferCapacitySec
                  )}`}
            </div>
          </div>

          {isContinuous && <span className="mode-badge live-rec">REC</span>}
        </button>

        <div className="search-box">
          <Search size={14} color="var(--text-muted)" />
          <input
            type="text"
            placeholder="Filtrar gravações ou notas..."
            value={query}
            onChange={(e) => setQuery(e.target.value)}
            aria-label="Filtrar gravações ou notas"
          />
        </div>
      </div>

      <div className="sessions-header">
        <span>Gravações Salvas</span>
        <span className="mono">{filteredSessions.length}</span>
      </div>

      <div className="sessions-list">
        {filteredSessions.length === 0 ? (
          <div
            style={{
              padding: "24px 12px",
              textAlign: "center",
              color: "var(--text-muted)",
              fontSize: "12.5px",
            }}
          >
            {query
              ? "Nenhuma gravação encontrada para esta busca."
              : "Nenhuma gravação salva ainda. Use Salvar Buffer ou Salvar e Continuar."}
          </div>
        ) : (
          filteredSessions.map((session) => {
            const isActive = selectedView === session.id;
            return (
              <div
                key={session.id}
                role="button"
                tabIndex={0}
                className={`session-item ${isActive ? "active" : ""}`}
                onClick={() => onSelectSession(session.id)}
                onKeyDown={(e) => {
                  if (e.key === "Enter" || e.key === " ") {
                    e.preventDefault();
                    onSelectSession(session.id);
                  }
                }}
              >
                <div className="session-item-top">
                  <span className="session-item-title" title={session.title}>
                    {session.title}
                  </span>
                  <button
                    type="button"
                    className="session-delete-btn"
                    title="Excluir gravação"
                    aria-label={`Excluir ${session.title}`}
                    onClick={(e) => {
                      e.stopPropagation();
                      onDeleteSession(session.id);
                    }}
                  >
                    <Trash2 size={13} />
                  </button>
                </div>

                <div className="session-item-meta">
                  <span className={`mode-badge ${session.mode}`}>
                    {session.mode === "buffer_only" ? "Highlight" : "Contínua"}
                  </span>
                  <span className="mono">{formatClock(session.duration_sec)}</span>
                  <span>·</span>
                  <span>{formatDateShort(session.created_at)}</span>
                  {session.notes.length > 0 && (
                    <span
                      style={{
                        marginLeft: "auto",
                        display: "inline-flex",
                        alignItems: "center",
                        gap: "3px",
                      }}
                      title={`${session.notes.length} nota(s)`}
                    >
                      <FileText size={11} />
                      <span className="mono">{session.notes.length}</span>
                    </span>
                  )}
                </div>
              </div>
            );
          })
        )}
      </div>
    </aside>
  );
};
