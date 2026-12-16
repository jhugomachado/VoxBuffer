import { getVersion } from "@tauri-apps/api/app";
import { convertFileSrc, invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { getCurrentWindow, LogicalSize } from "@tauri-apps/api/window";
import { open as openDialog, save as saveDialog } from "@tauri-apps/plugin-dialog";
import { relaunch } from "@tauri-apps/plugin-process";
import { check } from "@tauri-apps/plugin-updater";
import {
  ActionFeedback,
  AppSettings,
  AudioDeviceInfo,
  EngineSnapshot,
  EngineStateKind,
  HighlightPopupPayload,
  InitialAppState,
  KeyTestedPayload,
  LiveAnchor,
  RecordingSession,
  TelemetryPayload,
} from "../types/voxbuffer";
import { mockBackend } from "./mockBackend";

export function isTauriRuntime(): boolean {
  return typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;
}

export const voxApi = {
  async getInitialState(): Promise<InitialAppState> {
    if (!isTauriRuntime()) return mockBackend.getInitialState();
    return invoke<InitialAppState>("get_initial_state");
  },

  async listAudioDevices(): Promise<AudioDeviceInfo[]> {
    if (!isTauriRuntime()) return mockBackend.listAudioDevices();
    return invoke<AudioDeviceInfo[]>("list_audio_devices_cmd");
  },

  async listSessions(): Promise<RecordingSession[]> {
    if (!isTauriRuntime()) return mockBackend.listSessions();
    return invoke<RecordingSession[]>("list_sessions_cmd");
  },

  async getSession(sessionId: string): Promise<RecordingSession> {
    if (!isTauriRuntime()) return mockBackend.getSession(sessionId);
    return invoke<RecordingSession>("get_session_cmd", { sessionId });
  },

  async getEngineSnapshot(): Promise<EngineSnapshot> {
    if (!isTauriRuntime()) return mockBackend.getEngineSnapshot();
    return invoke<EngineSnapshot>("get_engine_snapshot_cmd");
  },

  async saveBufferOnly(): Promise<RecordingSession> {
    if (!isTauriRuntime()) return mockBackend.saveBufferOnly();
    return invoke<RecordingSession>("save_buffer_only_cmd");
  },

  async startContinuous(): Promise<RecordingSession> {
    if (!isTauriRuntime()) return mockBackend.startContinuous();
    return invoke<RecordingSession>("start_continuous_cmd");
  },

  async stopContinuous(): Promise<RecordingSession> {
    if (!isTauriRuntime()) return mockBackend.stopContinuous();
    return invoke<RecordingSession>("stop_continuous_cmd");
  },

  async togglePause(): Promise<EngineStateKind> {
    if (!isTauriRuntime()) return mockBackend.togglePause();
    return invoke<EngineStateKind>("toggle_pause_cmd");
  },

  async captureLiveAnchor(): Promise<LiveAnchor> {
    if (!isTauriRuntime()) return mockBackend.captureLiveAnchor();
    return invoke<LiveAnchor>("capture_live_anchor_cmd");
  },

  async renameActiveSession(title: string): Promise<EngineSnapshot> {
    if (!isTauriRuntime()) return mockBackend.renameActiveSession(title);
    return invoke<EngineSnapshot>("rename_active_session_cmd", { title });
  },

  async addLiveNote(
    text: string,
    anchorSample?: number,
    targetElapsedSec?: number
  ): Promise<EngineSnapshot> {
    if (!isTauriRuntime()) {
      return mockBackend.addLiveNote(text, anchorSample, targetElapsedSec);
    }
    return invoke<EngineSnapshot>("add_live_note_cmd", {
      text,
      anchorSample: anchorSample ?? null,
      targetElapsedSec: targetElapsedSec ?? null,
    });
  },

  async updateLiveNote(noteId: string, text: string): Promise<EngineSnapshot> {
    if (!isTauriRuntime()) return mockBackend.updateLiveNote(noteId, text);
    return invoke<EngineSnapshot>("update_live_note_cmd", { noteId, text });
  },

  async deleteLiveNote(noteId: string): Promise<EngineSnapshot> {
    if (!isTauriRuntime()) return mockBackend.deleteLiveNote(noteId);
    return invoke<EngineSnapshot>("delete_live_note_cmd", { noteId });
  },

  async addSessionNote(
    sessionId: string,
    timestampSec: number,
    text: string
  ): Promise<RecordingSession> {
    if (!isTauriRuntime()) {
      return mockBackend.addSessionNote(sessionId, timestampSec, text);
    }
    return invoke<RecordingSession>("add_session_note_cmd", {
      sessionId,
      timestampSec,
      text,
    });
  },

  async updateSessionNote(
    sessionId: string,
    noteId: string,
    text: string,
    timestampSec?: number
  ): Promise<RecordingSession> {
    if (!isTauriRuntime()) {
      return mockBackend.updateSessionNote(sessionId, noteId, text, timestampSec);
    }
    return invoke<RecordingSession>("update_session_note_cmd", {
      sessionId,
      noteId,
      text,
      timestampSec: timestampSec ?? null,
    });
  },

  async deleteSessionNote(
    sessionId: string,
    noteId: string
  ): Promise<RecordingSession> {
    if (!isTauriRuntime()) {
      return mockBackend.deleteSessionNote(sessionId, noteId);
    }
    return invoke<RecordingSession>("delete_session_note_cmd", {
      sessionId,
      noteId,
    });
  },

  async renameSession(
    sessionId: string,
    title: string
  ): Promise<RecordingSession> {
    if (!isTauriRuntime()) return mockBackend.renameSession(sessionId, title);
    return invoke<RecordingSession>("rename_session_cmd", { sessionId, title });
  },

  async deleteSession(sessionId: string): Promise<void> {
    if (!isTauriRuntime()) return mockBackend.deleteSession(sessionId);
    return invoke<void>("delete_session_cmd", { sessionId });
  },

  async exportSessionMarkdown(session: RecordingSession): Promise<boolean> {
    if (!isTauriRuntime()) {
      const md = mockBackend.exportSessionMarkdown(session.id);
      const blob = new Blob([md], { type: "text/markdown;charset=utf-8" });
      const url = URL.createObjectURL(blob);
      const a = document.createElement("a");
      a.href = url;
      a.download = `${session.title.replace(/[^\w\-]+/g, "_")}.md`;
      a.click();
      URL.revokeObjectURL(url);
      return true;
    }

    const safeName = session.title.replace(/[\\/:*?"<>|]+/g, "_");
    const destinationPath = await saveDialog({
      defaultPath: `${safeName}.md`,
      filters: [{ name: "Markdown", extensions: ["md"] }],
    });
    if (!destinationPath) return false;
    await invoke<string>("export_session_markdown_cmd", {
      sessionId: session.id,
      destinationPath,
    });
    return true;
  },

  async updateSettings(newSettings: AppSettings): Promise<AppSettings> {
    if (!isTauriRuntime()) return mockBackend.updateSettings(newSettings);
    return invoke<AppSettings>("update_settings_cmd", { newSettings });
  },

  async suspendHotkeys(suspended: boolean): Promise<void> {
    if (!isTauriRuntime()) {
      mockBackend.setHotkeysSuspended(suspended);
      return;
    }
    return invoke<void>("suspend_hotkeys_cmd", { suspended });
  },

  async setKeyTesterActive(active: boolean): Promise<void> {
    if (!isTauriRuntime()) return;
    return invoke<void>("set_key_tester_active_cmd", { active });
  },

  async setMicMonitoring(enabled: boolean): Promise<boolean> {
    if (!isTauriRuntime()) return mockBackend.setMicMonitoring(enabled);
    return invoke<boolean>("set_mic_monitoring_cmd", { enabled });
  },

  async getLastHighlightPopup(): Promise<HighlightPopupPayload | null> {
    if (!isTauriRuntime()) return mockBackend.getLastHighlightPopup();
    return invoke<HighlightPopupPayload | null>("get_last_highlight_popup_cmd");
  },

  async revealFileInExplorer(filePath: string): Promise<void> {
    if (!isTauriRuntime()) return;
    return invoke<void>("reveal_file_in_explorer_cmd", { filePath });
  },

  async chooseOutputDirectory(currentPath: string): Promise<string | null> {
    if (!isTauriRuntime()) return currentPath;
    const selected = await openDialog({
      directory: true,
      multiple: false,
      defaultPath: currentPath,
      title: "Escolher pasta para gravações do VoxBuffer",
    });
    return typeof selected === "string" ? selected : null;
  },

  async openSessionFolder(sessionId?: string): Promise<void> {
    if (!isTauriRuntime()) return;
    return invoke<void>("open_session_folder_cmd", {
      sessionId: sessionId ?? null,
    });
  },

  async configureWindowMode(
    mode: "compact" | "settings" | "meeting" | "saved"
  ): Promise<void> {
    if (!isTauriRuntime()) return;
    try {
      const win = getCurrentWindow();
      if (mode === "compact") {
        if (await win.isMaximized()) {
          await win.unmaximize();
        }
        await win.setMaximizable(false);
        await win.setResizable(false);
        await win.setMinSize(new LogicalSize(475, 530));
        await win.setSize(new LogicalSize(475, 530));
      } else if (mode === "settings") {
        if (await win.isMaximized()) {
          await win.unmaximize();
        }
        await win.setMaximizable(false);
        await win.setResizable(false);
        await win.setMinSize(new LogicalSize(640, 640));
        await win.setSize(new LogicalSize(640, 640));
      } else if (mode === "meeting") {
        await win.setResizable(true);
        await win.setMaximizable(true);
        await win.setMinSize(new LogicalSize(680, 480));
        if (!(await win.isMaximized())) {
          await win.setSize(new LogicalSize(820, 600));
        }
      } else {
        await win.setResizable(true);
        await win.setMaximizable(true);
        await win.setMinSize(new LogicalSize(760, 520));
        if (!(await win.isMaximized())) {
          await win.setSize(new LogicalSize(900, 620));
        }
      }
    } catch {
      // Ignore resize errors on restricted environments
    }
  },

  async onWindowUnmaximized(cb: () => void): Promise<() => void> {
    if (!isTauriRuntime()) return () => {};
    const win = getCurrentWindow();
    let wasMaximized = await win.isMaximized().catch(() => false);
    const unlisten = await win.onResized(async () => {
      const nowMaximized = await win.isMaximized().catch(() => false);
      if (wasMaximized && !nowMaximized) {
        cb();
      }
      wasMaximized = nowMaximized;
    });
    return unlisten;
  },

  async closeCurrentWindow(): Promise<void> {
    if (!isTauriRuntime()) return;
    try {
      await getCurrentWindow().close();
    } catch {
      // Ignore
    }
  },

  getSessionAudioUrl(sessionId: string): string {
    if (!isTauriRuntime()) return mockBackend.getAudioUrl(sessionId);
    return convertFileSrc(sessionId, "voxaudio");
  },

  async onTelemetry(cb: (payload: TelemetryPayload) => void): Promise<() => void> {
    if (!isTauriRuntime()) return mockBackend.onTelemetry(cb);
    return listen<TelemetryPayload>("voxbuffer://telemetry", (e) => cb(e.payload));
  },

  async onSessionsChanged(cb: () => void): Promise<() => void> {
    if (!isTauriRuntime()) return mockBackend.onSessionsChanged(cb);
    return listen("voxbuffer://sessions-changed", () => cb());
  },

  async onActionFeedback(
    cb: (payload: ActionFeedback) => void
  ): Promise<() => void> {
    if (!isTauriRuntime()) return mockBackend.onActionFeedback(cb);
    return listen<ActionFeedback>("voxbuffer://action-feedback", (e) =>
      cb(e.payload)
    );
  },

  async onFocusNote(cb: (anchor: LiveAnchor) => void): Promise<() => void> {
    if (!isTauriRuntime()) return mockBackend.onFocusNote(cb);
    return listen<LiveAnchor>("voxbuffer://focus-note", (e) => cb(e.payload));
  },

  async onSettingsChanged(
    cb: (settings: AppSettings) => void
  ): Promise<() => void> {
    if (!isTauriRuntime()) return mockBackend.onSettingsChanged(cb);
    return listen<AppSettings>("voxbuffer://settings-changed", (e) =>
      cb(e.payload)
    );
  },

  async onHighlightPopup(
    cb: (payload: HighlightPopupPayload) => void
  ): Promise<() => void> {
    if (!isTauriRuntime()) return mockBackend.onHighlightPopup(cb);
    return listen<HighlightPopupPayload>("voxbuffer://highlight-popup", (e) =>
      cb(e.payload)
    );
  },

  async onKeyTested(
    cb: (payload: KeyTestedPayload) => void
  ): Promise<() => void> {
    if (!isTauriRuntime()) return mockBackend.onKeyTested(cb);
    return listen<KeyTestedPayload>("voxbuffer://key-tested", (e) =>
      cb(e.payload)
    );
  },

  async getAppVersion(): Promise<string> {
    if (!isTauriRuntime()) return "0.1.0-web";
    return getVersion();
  },

  async checkForAppUpdate(): Promise<{
    available: boolean;
    version?: string;
    notes?: string;
    install?: (onProgress?: (pct: number | null) => void) => Promise<void>;
  }> {
    if (!isTauriRuntime()) {
      return { available: false };
    }
    const update = await check();
    if (!update) {
      return { available: false };
    }
    return {
      available: true,
      version: update.version,
      notes: update.body ?? undefined,
      install: async (onProgress) => {
        let downloaded = 0;
        let total = 0;
        await update.downloadAndInstall((event) => {
          if (event.event === "Started") {
            total = event.data.contentLength ?? 0;
            onProgress?.(total > 0 ? 0 : null);
          } else if (event.event === "Progress") {
            downloaded += event.data.chunkLength;
            if (total > 0) {
              onProgress?.(Math.min(100, Math.round((downloaded / total) * 100)));
            }
          } else if (event.event === "Finished") {
            onProgress?.(100);
          }
        });
        await relaunch();
      },
    };
  },
};
