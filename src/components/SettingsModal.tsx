import React, { useEffect, useState } from "react";
import { Download, FolderOpen, RefreshCw, RotateCcw, X } from "lucide-react";
import { voxApi } from "../services/api";
import {
  AppSettings,
  AudioDeviceInfo,
  DEFAULT_HOTKEYS,
  EngineStateKind,
  HOTKEY_METADATA,
  HotkeyAction,
} from "../types/voxbuffer";
import { estimateBufferRamMb, formatDb } from "../utils/format";
import { HotkeyRecorder } from "./HotkeyRecorder";

interface SettingsModalProps {
  settings: AppSettings;
  devices: AudioDeviceInfo[];
  engineState: EngineStateKind;
  availableUpdateVersion: string | null;
  installingUpdate: boolean;
  onCheckUpdate: () => Promise<{ available: boolean; version?: string }>;
  onInstallUpdate: () => void;
  onSave: (next: AppSettings) => Promise<void>;
  onClose: () => void;
}

type TabKey = "audio" | "hotkeys" | "general";

const HOTKEY_ACTIONS: HotkeyAction[] = [
  "save_buffer",
  "toggle_continuous_recording",
  "quick_note",
  "toggle_pause_buffer",
];

export const SettingsModal: React.FC<SettingsModalProps> = ({
  settings,
  devices,
  engineState,
  availableUpdateVersion,
  installingUpdate,
  onCheckUpdate,
  onInstallUpdate,
  onSave,
  onClose,
}) => {
  const [tab, setTab] = useState<TabKey>("audio");
  const [draft, setDraft] = useState<AppSettings>(() => ({
    ...settings,
    hotkeys: { ...settings.hotkeys },
  }));
  const [errorMsg, setErrorMsg] = useState<string | null>(null);
  const [saving, setSaving] = useState(false);
  const [appVersion, setAppVersion] = useState("0.1.0");
  const [checkingUpdate, setCheckingUpdate] = useState(false);
  const [updateCheckMsg, setUpdateCheckMsg] = useState<string | null>(null);

  useEffect(() => {
    void voxApi.getAppVersion().then(setAppVersion);
  }, []);

  const isContinuous = engineState === "continuous_recording";

  const handleHotkeyChange = (action: HotkeyAction, nextAccel: string) => {
    const duplicate = HOTKEY_ACTIONS.find(
      (a) => a !== action && draft.hotkeys[a] === nextAccel
    );
    if (duplicate) {
      setErrorMsg(
        `O atalho "${nextAccel}" já está em uso por "${HOTKEY_METADATA[duplicate].label}".`
      );
      return;
    }
    setErrorMsg(null);
    setDraft((prev) => ({
      ...prev,
      hotkeys: {
        ...prev.hotkeys,
        [action]: nextAccel,
      },
    }));
  };

  const handleSubmit = async () => {
    setSaving(true);
    setErrorMsg(null);
    try {
      await onSave(draft);
      onClose();
    } catch (err) {
      setErrorMsg(err instanceof Error ? err.message : String(err));
    } finally {
      setSaving(false);
    }
  };

  return (
    <div
      className="modal-backdrop"
      role="dialog"
      aria-modal="true"
      aria-label="Configurações do VoxBuffer"
      onClick={(e) => {
        if (e.target === e.currentTarget) onClose();
      }}
    >
      <div className="modal-card">
        <div className="modal-header">
          <h2>Configurações do VoxBuffer</h2>
          <button
            type="button"
            className="icon-btn icon-only"
            aria-label="Fechar configurações"
            onClick={onClose}
          >
            <X size={16} />
          </button>
        </div>

        <div className="modal-tabs">
          <button
            type="button"
            className={`modal-tab ${tab === "audio" ? "active" : ""}`}
            onClick={() => setTab("audio")}
          >
            Áudio e Buffer
          </button>
          <button
            type="button"
            className={`modal-tab ${tab === "hotkeys" ? "active" : ""}`}
            onClick={() => setTab("hotkeys")}
          >
            Atalhos de Teclado
          </button>
          <button
            type="button"
            className={`modal-tab ${tab === "general" ? "active" : ""}`}
            onClick={() => setTab("general")}
          >
            Geral e Aparência
          </button>
        </div>

        <div className="modal-body">
          {errorMsg && <div className="modal-error">{errorMsg}</div>}

          {tab === "audio" && (
            <>
              <div className="field-group">
                <label className="field-label" htmlFor="cfg-mic-select">
                  <span>Microfone do Notebook / Entrada</span>
                  {isContinuous && (
                    <span style={{ color: "var(--accent-amber)", fontSize: "11px" }}>
                      Bloqueado durante gravação contínua
                    </span>
                  )}
                </label>
                <select
                  id="cfg-mic-select"
                  className="field-select"
                  disabled={isContinuous}
                  value={draft.selected_device_id ?? "__default__"}
                  onChange={(e) =>
                    setDraft((p) => ({
                      ...p,
                      selected_device_id:
                        e.target.value === "__default__" ? null : e.target.value,
                    }))
                  }
                >
                  <option value="__default__">Padrão do Windows</option>
                  {devices.map((d) => (
                    <option key={d.id} value={d.id}>
                      {d.name} ({Math.round(d.sample_rate / 1000)} kHz · {d.channels}ch)
                    </option>
                  ))}
                </select>
              </div>

              <div className="field-group">
                <div className="field-label">
                  <span>Ganho Digital do Microfone</span>
                  <span className="mono">{formatDb(draft.gain_db)}</span>
                </div>
                <input
                  type="range"
                  min={-12}
                  max={30}
                  step={0.5}
                  value={draft.gain_db}
                  onChange={(e) =>
                    setDraft((p) => ({
                      ...p,
                      gain_db: parseFloat(e.target.value),
                    }))
                  }
                />
                <span className="field-help">
                  Aumenta a sensibilidade para capturar vozes distantes em salas
                  de reunião presenciais.
                </span>
              </div>

              <div className="toggle-row">
                <div>
                  <div className="field-label">Soft-Knee Limiter (Anti-Clipagem)</div>
                  <div className="field-help">
                    Comprime picos altos suavemente acima de -3 dBFS evitando
                    distorção quando o ganho está alto.
                  </div>
                </div>
                <button
                  type="button"
                  role="switch"
                  aria-checked={draft.soft_limiter}
                  className={`switch ${draft.soft_limiter ? "checked" : ""}`}
                  onClick={() =>
                    setDraft((p) => ({ ...p, soft_limiter: !p.soft_limiter }))
                  }
                />
              </div>

              <div className="toggle-row">
                <div>
                  <div className="field-label">Filtro Passa-Alta (80 Hz)</div>
                  <div className="field-help">
                    Reduz vibrações da mesa, ventilador do notebook e ar-condicionado.
                  </div>
                </div>
                <button
                  type="button"
                  role="switch"
                  aria-checked={draft.high_pass_filter}
                  className={`switch ${draft.high_pass_filter ? "checked" : ""}`}
                  onClick={() =>
                    setDraft((p) => ({
                      ...p,
                      high_pass_filter: !p.high_pass_filter,
                    }))
                  }
                />
              </div>

              <div className="field-group">
                <div className="field-label">
                  <span>Duração do Buffer Contínuo (Highlight)</span>
                  <span className="mono">
                    {draft.buffer_minutes} min (~
                    {estimateBufferRamMb(draft.buffer_minutes)} MB RAM)
                  </span>
                </div>
                <input
                  type="range"
                  min={1}
                  max={60}
                  step={1}
                  value={draft.buffer_minutes}
                  onChange={(e) =>
                    setDraft((p) => ({
                      ...p,
                      buffer_minutes: parseInt(e.target.value, 10),
                    }))
                  }
                />
                <span className="field-help">
                  Mantém os últimos {draft.buffer_minutes} minutos sempre prontos
                  para salvar em memória circular.
                </span>
              </div>

              <div className="field-group">
                <label className="field-label" htmlFor="cfg-output-dir">
                  Pasta de Gravações
                </label>
                <div style={{ display: "flex", gap: "8px" }}>
                  <input
                    id="cfg-output-dir"
                    type="text"
                    className="field-input"
                    style={{ flex: 1 }}
                    value={draft.output_dir}
                    onChange={(e) =>
                      setDraft((p) => ({ ...p, output_dir: e.target.value }))
                    }
                  />
                  <button
                    type="button"
                    className="icon-btn"
                    onClick={async () => {
                      const picked = await voxApi.chooseOutputDirectory(
                        draft.output_dir
                      );
                      if (picked) {
                        setDraft((p) => ({ ...p, output_dir: picked }));
                      }
                    }}
                  >
                    <FolderOpen size={14} />
                    <span>Escolher</span>
                  </button>
                </div>
              </div>
            </>
          )}

          {tab === "hotkeys" && (
            <>
              <div className="field-help">
                Clique em qualquer atalho e pressione a nova combinação no teclado.
                Atalhos funcionam globalmente no Windows mesmo com o VoxBuffer na
                bandeja.
              </div>

              {HOTKEY_ACTIONS.map((action) => (
                <div key={action} className="hotkey-row">
                  <div>
                    <div className="field-label">{HOTKEY_METADATA[action].label}</div>
                    <div className="field-help">
                      {HOTKEY_METADATA[action].description}
                    </div>
                  </div>
                  <HotkeyRecorder
                    value={draft.hotkeys[action]}
                    onChange={(accel) => handleHotkeyChange(action, accel)}
                    onError={setErrorMsg}
                  />
                </div>
              ))}
            </>
          )}

          {tab === "general" && (
            <>
              <div className="toggle-row">
                <div>
                  <div className="field-label">
                    Iniciar junto com o Windows
                  </div>
                  <div className="field-help">
                    Abre o VoxBuffer automaticamente ao ligar o PC, já em
                    segundo plano na bandeja com o buffer ativo.
                  </div>
                </div>
                <button
                  type="button"
                  role="switch"
                  aria-checked={draft.auto_start}
                  className={`switch ${draft.auto_start ? "checked" : ""}`}
                  onClick={() =>
                    setDraft((p) => ({
                      ...p,
                      auto_start: !p.auto_start,
                    }))
                  }
                />
              </div>

              <div className="toggle-row">
                <div>
                  <div className="field-label">
                    Minimizar para a bandeja ao fechar
                  </div>
                  <div className="field-help">
                    Mantém o buffer contínuo gravando em segundo plano perto do
                    relógio do Windows.
                  </div>
                </div>
                <button
                  type="button"
                  role="switch"
                  aria-checked={draft.minimize_to_tray}
                  className={`switch ${draft.minimize_to_tray ? "checked" : ""}`}
                  onClick={() =>
                    setDraft((p) => ({
                      ...p,
                      minimize_to_tray: !p.minimize_to_tray,
                    }))
                  }
                />
              </div>

              <div className="toggle-row">
                <div>
                  <div className="field-label">
                    Aviso discreto ao acionar atalhos
                  </div>
                  <div className="field-help">
                    Exibe confirmação visual imediata quando um highlight ou
                    gravação é iniciada.
                  </div>
                </div>
                <button
                  type="button"
                  role="switch"
                  aria-checked={draft.sound_feedback}
                  className={`switch ${draft.sound_feedback ? "checked" : ""}`}
                  onClick={() =>
                    setDraft((p) => ({
                      ...p,
                      sound_feedback: !p.sound_feedback,
                    }))
                  }
                />
              </div>

              <div className="field-group">
                <label className="field-label" htmlFor="cfg-theme">
                  Tema da Interface
                </label>
                <select
                  id="cfg-theme"
                  className="field-select"
                  value={draft.theme}
                  onChange={(e) =>
                    setDraft((p) => ({
                      ...p,
                      theme: e.target.value === "light" ? "light" : "dark",
                    }))
                  }
                >
                  <option value="dark">Escuro Estúdio</option>
                  <option value="light">Claro Papel</option>
                </select>
              </div>

              <div className="toggle-row">
                <div>
                  <div className="field-label">
                    Atualizações do VoxBuffer{" "}
                    <span className="mono" style={{ color: "var(--text-muted)" }}>
                      v{appVersion}
                    </span>
                  </div>
                  <div className="field-help">
                    {updateCheckMsg ??
                      (availableUpdateVersion
                        ? `Nova versão v${availableUpdateVersion} pronta para instalar.`
                        : "Verifica novas versões publicadas no GitHub Releases.")}
                  </div>
                </div>
                {availableUpdateVersion ? (
                  <button
                    type="button"
                    className="btn-primary"
                    disabled={installingUpdate}
                    onClick={onInstallUpdate}
                    style={{ display: "inline-flex", alignItems: "center", gap: "6px" }}
                  >
                    <Download size={14} />
                    <span>
                      {installingUpdate
                        ? "Atualizando..."
                        : `Instalar v${availableUpdateVersion}`}
                    </span>
                  </button>
                ) : (
                  <button
                    type="button"
                    className="icon-btn"
                    disabled={checkingUpdate}
                    onClick={async () => {
                      setCheckingUpdate(true);
                      setUpdateCheckMsg(null);
                      try {
                        const res = await onCheckUpdate();
                        if (res.available && res.version) {
                          setUpdateCheckMsg(
                            `Versão v${res.version} encontrada!`
                          );
                        } else {
                          setUpdateCheckMsg("Você já está na versão mais recente.");
                        }
                      } catch {
                        setUpdateCheckMsg("Não foi possível verificar agora.");
                      } finally {
                        setCheckingUpdate(false);
                      }
                    }}
                  >
                    <RefreshCw size={13} />
                    <span>
                      {checkingUpdate ? "Verificando..." : "Verificar agora"}
                    </span>
                  </button>
                )}
              </div>
            </>
          )}
        </div>

        <div className="modal-footer">
          <div>
            {tab === "hotkeys" && (
              <button
                type="button"
                className="icon-btn"
                onClick={() => {
                  setErrorMsg(null);
                  setDraft((p) => ({ ...p, hotkeys: { ...DEFAULT_HOTKEYS } }));
                }}
              >
                <RotateCcw size={13} />
                <span>Restaurar Padrões</span>
              </button>
            )}
          </div>

          <div className="modal-footer-right">
            <button type="button" className="btn-secondary" onClick={onClose}>
              Cancelar
            </button>
            <button
              type="button"
              className="btn-primary"
              disabled={saving}
              onClick={() => void handleSubmit()}
            >
              {saving ? "Salvando..." : "Salvar Alterações"}
            </button>
          </div>
        </div>
      </div>
    </div>
  );
};
