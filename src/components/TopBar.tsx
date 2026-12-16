import React from "react";
import { Download, Mic, Moon, Settings, Sun } from "lucide-react";
import {
  AppSettings,
  AudioDeviceInfo,
  EngineStateKind,
  ThemeMode,
} from "../types/voxbuffer";
import { formatDb } from "../utils/format";

interface TopBarProps {
  engineState: EngineStateKind;
  settings: AppSettings;
  devices: AudioDeviceInfo[];
  activeDeviceName: string | null;
  availableUpdateVersion: string | null;
  updateProgressPct: number | null;
  installingUpdate: boolean;
  onSelectDevice: (deviceId: string | null) => void;
  onChangeGain: (gainDb: number) => void;
  onToggleTheme: (next: ThemeMode) => void;
  onInstallUpdate: () => void;
  onOpenSettings: () => void;
}

export const TopBar: React.FC<TopBarProps> = ({
  engineState,
  settings,
  devices,
  activeDeviceName,
  availableUpdateVersion,
  updateProgressPct,
  installingUpdate,
  onSelectDevice,
  onChangeGain,
  onToggleTheme,
  onInstallUpdate,
  onOpenSettings,
}) => {
  const isContinuous = engineState === "continuous_recording";

  const statusLabel =
    engineState === "continuous_recording"
      ? "Gravando Contínuo"
      : engineState === "paused"
      ? "Buffer em Pausa"
      : "Buffer Ativo";

  const selectedValue = settings.selected_device_id ?? "__default__";

  return (
    <header className="topbar">
      <div className="topbar-left">
        <div className="brand">
          <svg
            width="24"
            height="24"
            viewBox="0 0 24 24"
            fill="none"
            aria-hidden="true"
          >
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
          <span>VoxBuffer</span>
        </div>

        <span className={`status-pill ${engineState}`}>
          <span className="status-dot" />
          {statusLabel}
        </span>

        {availableUpdateVersion && (
          <button
            type="button"
            className="icon-btn"
            disabled={installingUpdate}
            onClick={onInstallUpdate}
            style={{
              height: "28px",
              borderColor: "rgba(245, 158, 11, 0.45)",
              background: "var(--accent-amber-soft)",
              color: "var(--accent-amber)",
              fontWeight: 700,
              fontSize: "12px",
            }}
            title={`Clique para baixar e instalar a versão v${availableUpdateVersion}`}
          >
            <Download size={13} />
            <span>
              {installingUpdate
                ? updateProgressPct !== null
                  ? `Atualizando ${updateProgressPct}%`
                  : "Atualizando..."
                : `Atualizar v${availableUpdateVersion}`}
            </span>
          </button>
        )}
      </div>

      <div className="topbar-controls">
        <div
          className={`mic-picker ${isContinuous ? "locked" : ""}`}
          title={
            isContinuous
              ? "Pare a gravação contínua para trocar o microfone"
              : activeDeviceName
              ? `Microfone ativo: ${activeDeviceName}`
              : "Selecionar microfone de entrada"
          }
        >
          <Mic size={14} color="var(--text-secondary)" />
          <select
            aria-label="Microfone de entrada"
            disabled={isContinuous}
            value={selectedValue}
            onChange={(e) => {
              const v = e.target.value;
              onSelectDevice(v === "__default__" ? null : v);
            }}
          >
            <option value="__default__">
              Padrão do Sistema
              {devices.find((d) => d.is_default)
                ? ` (${devices.find((d) => d.is_default)!.name})`
                : ""}
            </option>
            {devices.map((dev) => (
              <option key={dev.id} value={dev.id}>
                {dev.name} ({Math.round(dev.sample_rate / 1000)} kHz)
              </option>
            ))}
          </select>
        </div>

        <div className="gain-inline" title="Ganho digital do microfone (-12 a +30 dB)">
          <span className="gain-inline-label">Ganho</span>
          <input
            type="range"
            className="gain-slider"
            aria-label="Ganho do microfone em dB"
            min={-12}
            max={30}
            step={0.5}
            value={settings.gain_db}
            onChange={(e) => onChangeGain(parseFloat(e.target.value))}
          />
          <span className="gain-readout mono">{formatDb(settings.gain_db)}</span>
        </div>

        <button
          type="button"
          className="icon-btn icon-only"
          aria-label="Alternar tema claro ou escuro"
          title={settings.theme === "dark" ? "Mudar para tema claro" : "Mudar para tema escuro"}
          onClick={() =>
            onToggleTheme(settings.theme === "dark" ? "light" : "dark")
          }
        >
          {settings.theme === "dark" ? <Sun size={15} /> : <Moon size={15} />}
        </button>

        <button
          type="button"
          className="icon-btn"
          onClick={onOpenSettings}
          title="Configurações de áudio, buffer e atalhos"
        >
          <Settings size={14} />
          <span>Configurações</span>
        </button>
      </div>
    </header>
  );
};
