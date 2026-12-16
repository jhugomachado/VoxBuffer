import React, { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { CheckCircle2, AlertCircle } from "lucide-react";
import { CaptureConsole } from "./components/CaptureConsole";
import { SessionsSidebar } from "./components/SessionsSidebar";
import { SettingsModal } from "./components/SettingsModal";
import { TimestampNotepad } from "./components/TimestampNotepad";
import { TopBar } from "./components/TopBar";
import { WaveformPlayer } from "./components/WaveformPlayer";
import { voxApi } from "./services/api";
import {
  ActionFeedback,
  AppSettings,
  AudioDeviceInfo,
  EngineSnapshot,
  LiveAnchor,
  RecordingSession,
  TelemetryPayload,
  ThemeMode,
} from "./types/voxbuffer";

function playSubtleChime(kind: ActionFeedback["kind"]) {
  try {
    const AudioCtx = window.AudioContext;
    if (!AudioCtx) return;
    const ctx = new AudioCtx();
    const osc = ctx.createOscillator();
    const gain = ctx.createGain();
    osc.type = "sine";
    const freq =
      kind === "continuous_started"
        ? 660
        : kind === "continuous_stopped"
        ? 520
        : 780;
    osc.frequency.setValueAtTime(freq, ctx.currentTime);
    gain.gain.setValueAtTime(0.04, ctx.currentTime);
    gain.gain.exponentialRampToValueAtTime(0.0001, ctx.currentTime + 0.14);
    osc.connect(gain);
    gain.connect(ctx.destination);
    osc.start();
    osc.stop(ctx.currentTime + 0.15);
    setTimeout(() => void ctx.close(), 300);
  } catch {
    // Ignore audio context restrictions
  }
}

export const App: React.FC = () => {
  const [settings, setSettings] = useState<AppSettings | null>(null);
  const [snapshot, setSnapshot] = useState<EngineSnapshot | null>(null);
  const [telemetry, setTelemetry] = useState<TelemetryPayload | null>(null);
  const [sessions, setSessions] = useState<RecordingSession[]>([]);
  const [devices, setDevices] = useState<AudioDeviceInfo[]>([]);

  const [selectedView, setSelectedView] = useState<"live" | string>("live");
  const [playerTimeSec, setPlayerTimeSec] = useState(0);
  const [seekRequest, setSeekRequest] = useState<{
    seq: number;
    time: number;
    autoPlay: boolean;
  } | null>(null);

  const [quickNoteTrigger, setQuickNoteTrigger] = useState<{
    seq: number;
    anchor: LiveAnchor;
  } | null>(null);

  const [settingsOpen, setSettingsOpen] = useState(false);
  const [busyAction, setBusyAction] = useState(false);
  const [availableUpdate, setAvailableUpdate] = useState<{
    version: string;
    install: (onProgress?: (pct: number | null) => void) => Promise<void>;
  } | null>(null);
  const [installingUpdate, setInstallingUpdate] = useState(false);
  const [updateProgressPct, setUpdateProgressPct] = useState<number | null>(null);
  const [toast, setToast] = useState<{
    message: string;
    isError: boolean;
    sessionId?: string | null;
  } | null>(null);

  const toastTimerRef = useRef<number | null>(null);
  const settingsRef = useRef<AppSettings | null>(null);

  const showToast = useCallback(
    (message: string, isError = false, sessionId?: string | null) => {
      if (toastTimerRef.current) {
        window.clearTimeout(toastTimerRef.current);
      }
      setToast({ message, isError, sessionId });
      toastTimerRef.current = window.setTimeout(() => {
        setToast(null);
      }, 4200);
    },
    []
  );

  const refreshSessionsAndSnapshot = useCallback(async () => {
    const [nextSessions, nextSnap] = await Promise.all([
      voxApi.listSessions(),
      voxApi.getEngineSnapshot(),
    ]);
    setSessions(nextSessions);
    setSnapshot(nextSnap);
  }, []);

  useEffect(() => {
    let mounted = true;
    const cleanups: Array<() => void> = [];

    (async () => {
      const init = await voxApi.getInitialState();
      if (!mounted) return;
      setSettings(init.settings);
      settingsRef.current = init.settings;
      setSnapshot(init.snapshot);
      setSessions(init.sessions);
      setDevices(init.devices);
      setTelemetry({
        state: init.snapshot.state,
        sample_rate: init.snapshot.sample_rate,
        buffer_capacity_sec: init.snapshot.buffer_capacity_sec,
        buffer_filled_sec: init.snapshot.buffer_filled_sec,
        continuous_elapsed_sec: init.snapshot.continuous_elapsed_sec,
        total_samples_written: init.snapshot.total_samples_written,
        meter: init.snapshot.meter,
        live_peaks: init.snapshot.live_peaks,
        mic_error: init.mic_error,
        active_device_name: init.active_device_name,
      });

      cleanups.push(
        await voxApi.onTelemetry((payload) => {
          if (!mounted) return;
          setTelemetry(payload);
          setSnapshot((prev) =>
            prev
              ? {
                  ...prev,
                  state: payload.state,
                  sample_rate: payload.sample_rate,
                  buffer_capacity_sec: payload.buffer_capacity_sec,
                  buffer_filled_sec: payload.buffer_filled_sec,
                  continuous_elapsed_sec: payload.continuous_elapsed_sec,
                  total_samples_written: payload.total_samples_written,
                  live_peaks: payload.live_peaks,
                  meter: payload.meter,
                  active_session: prev.active_session
                    ? {
                        ...prev.active_session,
                        duration_sec:
                          (prev.active_session.trigger_offset_sec ?? 0) +
                          payload.continuous_elapsed_sec,
                      }
                    : null,
                }
              : prev
          );
        })
      );

      cleanups.push(
        await voxApi.onSessionsChanged(() => {
          if (!mounted) return;
          void refreshSessionsAndSnapshot();
        })
      );

      cleanups.push(
        await voxApi.onActionFeedback((fb) => {
          if (!mounted) return;
          const isErr = fb.kind === "error";
          if (!isErr && settingsRef.current?.sound_feedback) {
            playSubtleChime(fb.kind);
          }
          showToast(fb.message, isErr, fb.session_id);
          void refreshSessionsAndSnapshot();
        })
      );

      cleanups.push(
        await voxApi.onFocusNote((anchor) => {
          if (!mounted) return;
          setQuickNoteTrigger((prev) => ({
            seq: (prev?.seq ?? 0) + 1,
            anchor,
          }));
        })
      );

      cleanups.push(
        await voxApi.onSettingsChanged((next) => {
          if (!mounted) return;
          setSettings(next);
          settingsRef.current = next;
        })
      );
    })();

    return () => {
      mounted = false;
      cleanups.forEach((fn) => fn());
    };
  }, [refreshSessionsAndSnapshot, showToast]);

  // Keep draft note expiration/age refreshed every second when buffering
  useEffect(() => {
    if (!snapshot || snapshot.draft_notes.length === 0) return;
    const id = window.setInterval(() => {
      void voxApi.getEngineSnapshot().then(setSnapshot);
    }, 1000);
    return () => window.clearInterval(id);
  }, [snapshot?.draft_notes.length]);

  useEffect(() => {
    if (!settings) return;
    settingsRef.current = settings;
    document.documentElement.setAttribute("data-theme", settings.theme);
  }, [settings]);

  const applyUpdatedSettings = async (next: AppSettings) => {
    const saved = await voxApi.updateSettings(next);
    setSettings(saved);
    settingsRef.current = saved;
    const nextSnap = await voxApi.getEngineSnapshot();
    setSnapshot(nextSnap);
  };

  const handleSaveBufferOnly = async () => {
    setBusyAction(true);
    try {
      const created = await voxApi.saveBufferOnly();
      if (settings?.sound_feedback) playSubtleChime("buffer_saved");
      await refreshSessionsAndSnapshot();
      showToast(`Highlight salvo: ${created.title}`, false, created.id);
    } catch (err) {
      showToast(err instanceof Error ? err.message : String(err), true);
    } finally {
      setBusyAction(false);
    }
  };

  const handleStartContinuous = async () => {
    setBusyAction(true);
    try {
      await voxApi.startContinuous();
      if (settings?.sound_feedback) playSubtleChime("continuous_started");
      await refreshSessionsAndSnapshot();
      setSelectedView("live");
      showToast("Buffer salvo — gravação contínua iniciada");
    } catch (err) {
      showToast(err instanceof Error ? err.message : String(err), true);
    } finally {
      setBusyAction(false);
    }
  };

  const handleStopContinuous = async () => {
    setBusyAction(true);
    try {
      const finished = await voxApi.stopContinuous();
      if (settings?.sound_feedback) playSubtleChime("continuous_stopped");
      await refreshSessionsAndSnapshot();
      setSelectedView(finished.id);
      showToast(`Gravação finalizada: ${finished.title}`);
    } catch (err) {
      showToast(err instanceof Error ? err.message : String(err), true);
    } finally {
      setBusyAction(false);
    }
  };

  const handleTogglePause = async () => {
    try {
      const nextState = await voxApi.togglePause();
      await refreshSessionsAndSnapshot();
      showToast(
        nextState === "paused"
          ? "Microfone em pausa"
          : "Escuta em buffer retomada"
      );
    } catch (err) {
      showToast(err instanceof Error ? err.message : String(err), true);
    }
  };

  const handleDeleteSession = async (sessionId: string) => {
    try {
      await voxApi.deleteSession(sessionId);
      if (selectedView === sessionId) {
        setSelectedView("live");
      }
      await refreshSessionsAndSnapshot();
      showToast("Gravação excluída");
    } catch (err) {
      showToast(err instanceof Error ? err.message : String(err), true);
    }
  };

  const selectedSession = useMemo(() => {
    if (selectedView === "live") return null;
    return sessions.find((s) => s.id === selectedView) ?? null;
  }, [selectedView, sessions]);

  // If currently selected saved session was deleted externally, fall back to live
  useEffect(() => {
    if (selectedView !== "live" && !selectedSession && sessions.length >= 0) {
      // Wait briefly only if sessions are loaded
      if (settings) {
        setSelectedView("live");
      }
    }
  }, [selectedView, selectedSession, sessions.length, settings]);

  const handleCheckUpdate = useCallback(async () => {
    const res = await voxApi.checkForAppUpdate();
    if (res.available && res.version && res.install) {
      setAvailableUpdate({ version: res.version, install: res.install });
      return { available: true, version: res.version };
    }
    setAvailableUpdate(null);
    return { available: false };
  }, []);

  const handleInstallUpdate = useCallback(async () => {
    if (!availableUpdate || installingUpdate) return;
    if (telemetry?.state === "continuous_recording") {
      showToast(
        "Pare a gravação contínua antes de atualizar o VoxBuffer.",
        true
      );
      return;
    }
    setInstallingUpdate(true);
    setUpdateProgressPct(0);
    try {
      await availableUpdate.install((pct) => setUpdateProgressPct(pct));
    } catch (err) {
      setInstallingUpdate(false);
      setUpdateProgressPct(null);
      showToast(
        err instanceof Error
          ? `Erro ao atualizar: ${err.message}`
          : "Erro ao instalar atualização.",
        true
      );
    }
  }, [availableUpdate, installingUpdate, telemetry?.state, showToast]);

  useEffect(() => {
    const timer = window.setTimeout(() => {
      void handleCheckUpdate().catch(() => {});
    }, 4000);
    return () => window.clearTimeout(timer);
  }, [handleCheckUpdate]);

  if (!settings || !snapshot || !telemetry) {
    return (
      <div
        className="app-shell"
        style={{
          alignItems: "center",
          justifyContent: "center",
          color: "var(--text-secondary)",
        }}
      >
        Inicializando motor de áudio VoxBuffer...
      </div>
    );
  }

  const activeMode: "live" | "saved" =
    selectedView === "live" || !selectedSession ? "live" : "saved";

  return (
    <div className="app-shell">
      <TopBar
        engineState={telemetry.state}
        settings={settings}
        devices={devices}
        activeDeviceName={telemetry.active_device_name}
        availableUpdateVersion={availableUpdate?.version ?? null}
        updateProgressPct={updateProgressPct}
        installingUpdate={installingUpdate}
        onSelectDevice={(deviceId) => {
          void applyUpdatedSettings({
            ...settings,
            selected_device_id: deviceId,
          }).catch((err) =>
            showToast(err instanceof Error ? err.message : String(err), true)
          );
        }}
        onChangeGain={(gainDb) => {
          const next = { ...settings, gain_db: gainDb };
          setSettings(next);
          void voxApi.updateSettings(next);
        }}
        onToggleTheme={(theme: ThemeMode) => {
          void applyUpdatedSettings({ ...settings, theme });
        }}
        onInstallUpdate={() => void handleInstallUpdate()}
        onOpenSettings={() => {
          void voxApi.listAudioDevices().then(setDevices);
          setSettingsOpen(true);
        }}
      />

      <main className="workspace">
        <SessionsSidebar
          selectedView={selectedView}
          engineState={telemetry.state}
          bufferFilledSec={telemetry.buffer_filled_sec}
          bufferCapacitySec={telemetry.buffer_capacity_sec}
          continuousElapsedSec={telemetry.continuous_elapsed_sec}
          activeSessionId={snapshot.active_session?.id ?? null}
          sessions={sessions}
          onSelectLive={() => setSelectedView("live")}
          onSelectSession={(id) => {
            setSelectedView(id);
            setPlayerTimeSec(0);
          }}
          onDeleteSession={(id) => void handleDeleteSession(id)}
        />

        <div className="main-pane">
          {activeMode === "live" ? (
            <CaptureConsole
              settings={settings}
              telemetry={telemetry}
              busyAction={busyAction}
              onSaveBufferOnly={() => void handleSaveBufferOnly()}
              onStartContinuous={() => void handleStartContinuous()}
              onStopContinuous={() => void handleStopContinuous()}
              onTogglePause={() => void handleTogglePause()}
              onChangeBufferMinutes={(minutes) => {
                void applyUpdatedSettings({
                  ...settings,
                  buffer_minutes: minutes,
                });
              }}
            />
          ) : (
            <WaveformPlayer
              session={selectedSession!}
              currentTime={playerTimeSec}
              seekRequest={seekRequest}
              onTimeUpdate={setPlayerTimeSec}
              onRenameSession={(title) => {
                void voxApi
                  .renameSession(selectedSession!.id, title)
                  .then((updated) => {
                    setSessions((prev) =>
                      prev.map((s) => (s.id === updated.id ? updated : s))
                    );
                  });
              }}
              onExportMarkdown={() => {
                void voxApi.exportSessionMarkdown(selectedSession!).then((ok) => {
                  if (ok) showToast("Notas exportadas em Markdown (.md)");
                });
              }}
              onBackToLive={() => setSelectedView("live")}
            />
          )}

          <TimestampNotepad
            mode={activeMode}
            snapshot={snapshot}
            savedSession={selectedSession}
            playerTimeSec={playerTimeSec}
            quickNoteTrigger={quickNoteTrigger}
            onAddLiveNote={async (text, anchorSample, targetElapsedSec) => {
              const next = await voxApi.addLiveNote(
                text,
                anchorSample,
                targetElapsedSec
              );
              setSnapshot(next);
            }}
            onUpdateLiveNote={async (noteId, text) => {
              const next = await voxApi.updateLiveNote(noteId, text);
              setSnapshot(next);
            }}
            onDeleteLiveNote={async (noteId) => {
              const next = await voxApi.deleteLiveNote(noteId);
              setSnapshot(next);
            }}
            onAddSessionNote={async (timestampSec, text) => {
              if (!selectedSession) return;
              const updated = await voxApi.addSessionNote(
                selectedSession.id,
                timestampSec,
                text
              );
              setSessions((prev) =>
                prev.map((s) => (s.id === updated.id ? updated : s))
              );
            }}
            onUpdateSessionNote={async (noteId, text) => {
              if (!selectedSession) return;
              const updated = await voxApi.updateSessionNote(
                selectedSession.id,
                noteId,
                text
              );
              setSessions((prev) =>
                prev.map((s) => (s.id === updated.id ? updated : s))
              );
            }}
            onDeleteSessionNote={async (noteId) => {
              if (!selectedSession) return;
              const updated = await voxApi.deleteSessionNote(
                selectedSession.id,
                noteId
              );
              setSessions((prev) =>
                prev.map((s) => (s.id === updated.id ? updated : s))
              );
            }}
            onSeekTo={(ts) => {
              setSeekRequest((prev) => ({
                seq: (prev?.seq ?? 0) + 1,
                time: ts,
                autoPlay: true,
              }));
            }}
          />
        </div>
      </main>

      {settingsOpen && (
        <SettingsModal
          settings={settings}
          devices={devices}
          engineState={telemetry.state}
          availableUpdateVersion={availableUpdate?.version ?? null}
          installingUpdate={installingUpdate}
          onCheckUpdate={handleCheckUpdate}
          onInstallUpdate={() => void handleInstallUpdate()}
          onSave={applyUpdatedSettings}
          onClose={() => setSettingsOpen(false)}
        />
      )}

      {toast && (
        <div className={`toast ${toast.isError ? "error" : ""}`} role="status">
          {toast.isError ? (
            <AlertCircle size={16} />
          ) : (
            <CheckCircle2 size={16} color="var(--accent-emerald)" />
          )}
          <span>{toast.message}</span>
          {toast.sessionId && !toast.isError && (
            <button
              type="button"
              className="mini-btn"
              onClick={() => {
                setSelectedView(toast.sessionId!);
                setToast(null);
              }}
            >
              Abrir
            </button>
          )}
        </div>
      )}
    </div>
  );
};

export default App;
