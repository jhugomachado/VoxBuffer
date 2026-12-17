import React, { useCallback, useEffect, useRef, useState } from "react";
import { AlertCircle, CheckCircle2 } from "lucide-react";
import { CompactConsole } from "./components/CompactConsole";
import { HighlightPopup } from "./components/HighlightPopup";
import { MeetingWorkspace } from "./components/MeetingWorkspace";
import { SavedRecordingsView } from "./components/SavedRecordingsView";
import { SettingsModal } from "./components/SettingsModal";
import { isTauriRuntime, voxApi } from "./services/api";
import {
  ActionFeedback,
  AppSettings,
  AudioDeviceInfo,
  EngineSnapshot,
  HighlightPopupPayload,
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

type ViewMode = "compact" | "meeting" | "saved";

export const App: React.FC = () => {
  const [settings, setSettings] = useState<AppSettings | null>(null);
  const [snapshot, setSnapshot] = useState<EngineSnapshot | null>(null);
  const [telemetry, setTelemetry] = useState<TelemetryPayload | null>(null);
  const [sessions, setSessions] = useState<RecordingSession[]>([]);
  const [devices, setDevices] = useState<AudioDeviceInfo[]>([]);
  const [micMonitoring, setMicMonitoring] = useState(false);

  const [viewMode, setViewMode] = useState<ViewMode>("compact");
  const [savedFocusId, setSavedFocusId] = useState<string | null>(null);

  const [quickNoteTrigger, setQuickNoteTrigger] = useState<{
    seq: number;
    anchor: LiveAnchor;
  } | null>(null);

  const [inlinePopup, setInlinePopup] = useState<HighlightPopupPayload | null>(
    null
  );

  const [settingsOpen, setSettingsOpen] = useState(false);
  const [busyAction, setBusyAction] = useState(false);
  const [availableUpdate, setAvailableUpdate] = useState<{
    version: string;
    install: (onProgress?: (pct: number | null) => void) => Promise<void>;
  } | null>(null);
  const [installingUpdate, setInstallingUpdate] = useState(false);
  const [updateProgressPct, setUpdateProgressPct] = useState<number | null>(
    null
  );
  const [toast, setToast] = useState<{
    message: string;
    isError: boolean;
  } | null>(null);

  const toastTimerRef = useRef<number | null>(null);
  const settingsRef = useRef<AppSettings | null>(null);

  const showToast = useCallback((message: string, isError = false) => {
    if (toastTimerRef.current) {
      window.clearTimeout(toastTimerRef.current);
    }
    setToast({ message, isError });
    toastTimerRef.current = window.setTimeout(() => {
      setToast(null);
    }, 3600);
  }, []);

  const refreshSessionsAndSnapshot = useCallback(async () => {
    const [nextSessions, nextSnap] = await Promise.all([
      voxApi.listSessions(),
      voxApi.getEngineSnapshot(),
    ]);
    setSessions(nextSessions);
    setSnapshot(nextSnap);
    if (nextSnap.state === "continuous_recording") {
      setViewMode("meeting");
    }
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
      setMicMonitoring(init.mic_monitoring);
      if (init.snapshot.state === "continuous_recording") {
        setViewMode("meeting");
      }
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
          if (fb.kind === "continuous_started") {
            setViewMode("meeting");
          } else if (fb.kind === "continuous_stopped" && fb.session_id) {
            setSavedFocusId(fb.session_id);
            setViewMode("saved");
          }
          if (fb.kind !== "buffer_saved" || isErr) {
            showToast(fb.message, isErr);
          }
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

      // In browser preview (non-Tauri), render the bottom-right Highlight popup inline
      if (!isTauriRuntime()) {
        cleanups.push(
          await voxApi.onHighlightPopup((payload) => {
            if (!mounted) return;
            setInlinePopup(payload);
          })
        );
      }
    })();

    return () => {
      mounted = false;
      cleanups.forEach((fn) => fn());
    };
  }, [refreshSessionsAndSnapshot, showToast]);

  // Apply theme
  useEffect(() => {
    if (!settings) return;
    settingsRef.current = settings;
    document.documentElement.setAttribute("data-theme", settings.theme);
  }, [settings]);

  const effectiveView: ViewMode =
    telemetry?.state === "continuous_recording" ? "meeting" : viewMode;
  const windowMode: "compact" | "settings" | "meeting" | "saved" =
    settingsOpen && effectiveView === "compact" ? "settings" : effectiveView;
  const windowModeRef = useRef(windowMode);
  windowModeRef.current = windowMode;

  // Automatically adapt & lock desktop window size per mode
  useEffect(() => {
    void voxApi.configureWindowMode(windowMode);
  }, [windowMode]);

  // When leaving maximized/fullscreen via Windows Restore, snap cleanly to the active mode's ideal size
  useEffect(() => {
    let cleanup: (() => void) | null = null;
    void voxApi
      .onWindowUnmaximized(() => {
        void voxApi.configureWindowMode(windowModeRef.current);
      })
      .then((fn) => {
        cleanup = fn;
      });
    return () => {
      cleanup?.();
    };
  }, []);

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
      showToast("Encerre a reunião antes de atualizar o VoxBuffer.", true);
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

  const applyUpdatedSettings = async (next: AppSettings) => {
    const saved = await voxApi.updateSettings(next);
    setSettings(saved);
    settingsRef.current = saved;
    const nextSnap = await voxApi.getEngineSnapshot();
    setSnapshot(nextSnap);
  };

  const handleToggleMonitoring = async () => {
    try {
      const next = await voxApi.setMicMonitoring(!micMonitoring);
      setMicMonitoring(next);
    } catch (err) {
      setMicMonitoring(false);
      showToast(
        err instanceof Error
          ? err.message
          : "Não foi possível ativar o retorno do microfone.",
        true
      );
    }
  };

  const handleSaveHighlight = async () => {
    setBusyAction(true);
    try {
      await voxApi.saveBufferOnly();
      if (settings?.sound_feedback) playSubtleChime("buffer_saved");
      await refreshSessionsAndSnapshot();
    } catch (err) {
      showToast(err instanceof Error ? err.message : String(err), true);
    } finally {
      setBusyAction(false);
    }
  };

  const handleStartMeeting = async () => {
    setBusyAction(true);
    try {
      await voxApi.startContinuous();
      if (settings?.sound_feedback) playSubtleChime("continuous_started");
      await refreshSessionsAndSnapshot();
      setViewMode("meeting");
    } catch (err) {
      showToast(err instanceof Error ? err.message : String(err), true);
    } finally {
      setBusyAction(false);
    }
  };

  const handleStopMeeting = async () => {
    setBusyAction(true);
    try {
      const finished = await voxApi.stopContinuous();
      if (settings?.sound_feedback) playSubtleChime("continuous_stopped");
      await refreshSessionsAndSnapshot();
      setSavedFocusId(finished.id);
      setViewMode("saved");
      showToast(`Reunião salva: ${finished.title}`);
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
        nextState === "paused" ? "Microfone pausado" : "Microfone retomado"
      );
    } catch (err) {
      showToast(err instanceof Error ? err.message : String(err), true);
    }
  };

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
        Preparando microfone...
      </div>
    );
  }

  return (
    <div className="app-shell">
      {effectiveView === "compact" && (
        <CompactConsole
          settings={settings}
          telemetry={telemetry}
          devices={devices}
          sessionsCount={sessions.length}
          micMonitoring={micMonitoring}
          busyAction={busyAction}
          availableUpdateVersion={availableUpdate?.version ?? null}
          updateProgressPct={updateProgressPct}
          installingUpdate={installingUpdate}
          onSaveHighlight={() => void handleSaveHighlight()}
          onStartMeeting={() => void handleStartMeeting()}
          onTogglePause={() => void handleTogglePause()}
          onChangeBufferMinutes={(minutes) => {
            void applyUpdatedSettings({ ...settings, buffer_minutes: minutes });
          }}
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
          onToggleMonitoring={() => void handleToggleMonitoring()}
          onToggleTheme={(theme: ThemeMode) => {
            void applyUpdatedSettings({ ...settings, theme });
          }}
          onOpenSaved={() => {
            setSavedFocusId(sessions[0]?.id ?? null);
            setViewMode("saved");
          }}
          onOpenSettings={() => {
            void voxApi.listAudioDevices().then(setDevices);
            setSettingsOpen(true);
          }}
          onInstallUpdate={() => void handleInstallUpdate()}
        />
      )}

      {effectiveView === "meeting" && (
        <MeetingWorkspace
          snapshot={snapshot}
          telemetry={telemetry}
          gainDb={settings.gain_db}
          micMonitoring={micMonitoring}
          busyAction={busyAction}
          quickNoteTrigger={quickNoteTrigger}
          onStopMeeting={() => void handleStopMeeting()}
          onRenameMeeting={(title) => {
            void voxApi.renameActiveSession(title).then(setSnapshot);
          }}
          onChangeGain={(gainDb) => {
            const next = { ...settings, gain_db: gainDb };
            setSettings(next);
            void voxApi.updateSettings(next);
          }}
          onAddNote={async (text, targetElapsedSec) => {
            const next = await voxApi.addLiveNote(
              text,
              undefined,
              targetElapsedSec
            );
            setSnapshot(next);
          }}
          onUpdateNote={async (noteId, text) => {
            const next = await voxApi.updateLiveNote(noteId, text);
            setSnapshot(next);
          }}
          onDeleteNote={async (noteId) => {
            const next = await voxApi.deleteLiveNote(noteId);
            setSnapshot(next);
          }}
          onToggleMonitoring={() => void handleToggleMonitoring()}
        />
      )}

      {effectiveView === "saved" && (
        <SavedRecordingsView
          sessions={sessions}
          initialSessionId={savedFocusId}
          onBackToCompact={() => setViewMode("compact")}
          onRenameSession={(id, title) => {
            void voxApi.renameSession(id, title).then((updated) => {
              setSessions((prev) =>
                prev.map((s) => (s.id === updated.id ? updated : s))
              );
            });
          }}
          onDeleteSession={(id) => {
            void voxApi.deleteSession(id).then(() => {
              void refreshSessionsAndSnapshot();
              showToast("Gravação excluída");
            });
          }}
          onExportMarkdown={(session) => {
            void voxApi.exportSessionMarkdown(session).then((ok) => {
              if (ok) showToast("Ata exportada (.md)");
            });
          }}
          onAddSessionNote={async (sessionId, ts, text) => {
            const updated = await voxApi.addSessionNote(sessionId, ts, text);
            setSessions((prev) =>
              prev.map((s) => (s.id === updated.id ? updated : s))
            );
          }}
          onUpdateSessionNote={async (sessionId, noteId, text) => {
            const updated = await voxApi.updateSessionNote(
              sessionId,
              noteId,
              text
            );
            setSessions((prev) =>
              prev.map((s) => (s.id === updated.id ? updated : s))
            );
          }}
          onDeleteSessionNote={async (sessionId, noteId) => {
            const updated = await voxApi.deleteSessionNote(sessionId, noteId);
            setSessions((prev) =>
              prev.map((s) => (s.id === updated.id ? updated : s))
            );
          }}
        />
      )}

      {settingsOpen && (
        <SettingsModal
          settings={settings}
          devices={devices}
          engineState={telemetry.state}
          telemetry={telemetry}
          micMonitoring={micMonitoring}
          availableUpdateVersion={availableUpdate?.version ?? null}
          installingUpdate={installingUpdate}
          onToggleMonitoring={() => void handleToggleMonitoring()}
          onLiveGainPreview={(gainDb) => {
            const next = { ...settings, gain_db: gainDb };
            setSettings(next);
            void voxApi.updateSettings(next);
          }}
          onLiveVoiceEnhancePreview={(enabled) => {
            const next = { ...settings, voice_enhance: enabled };
            setSettings(next);
            void voxApi.updateSettings(next);
          }}
          onCheckUpdate={handleCheckUpdate}
          onInstallUpdate={() => void handleInstallUpdate()}
          onSave={applyUpdatedSettings}
          onClose={() => {
            setMicMonitoring(false);
            setSettingsOpen(false);
          }}
        />
      )}

      {!isTauriRuntime() && inlinePopup && (
        <HighlightPopup
          inlinePayload={inlinePopup}
          onDismissInline={() => setInlinePopup(null)}
        />
      )}

      {toast && (
        <div className={`toast ${toast.isError ? "error" : ""}`} role="status">
          {toast.isError ? (
            <AlertCircle size={15} />
          ) : (
            <CheckCircle2 size={15} color="var(--accent-emerald)" />
          )}
          <span>{toast.message}</span>
        </div>
      )}
    </div>
  );
};

export default App;
