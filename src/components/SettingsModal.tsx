import React, { useEffect, useState } from "react";
import {
  Download,
  FolderOpen,
  Headphones,
  Keyboard,
  RefreshCw,
  RotateCcw,
  X,
} from "lucide-react";
import { voxApi } from "../services/api";
import {
  AppSettings,
  AudioDeviceInfo,
  DEFAULT_HOTKEYS,
  EngineStateKind,
  HOTKEY_METADATA,
  HotkeyAction,
  TelemetryPayload,
} from "../types/voxbuffer";
import {
  describeSignalLevel,
  formatHotkeyLabel,
  formatMicVolumeLabel,
} from "../utils/format";
import { KeyTesterModal } from "./KeyTesterModal";

interface SettingsModalProps {
  settings: AppSettings;
  devices: AudioDeviceInfo[];
  engineState: EngineStateKind;
  telemetry: TelemetryPayload;
  micMonitoring: boolean;
  availableUpdateVersion: string | null;
  installingUpdate: boolean;
  onToggleMonitoring: () => void;
  onLiveGainPreview: (gainDb: number) => void;
  onLiveVoiceEnhancePreview: (enabled: boolean) => void;
  onCheckUpdate: () => Promise<{ available: boolean; version?: string }>;
  onInstallUpdate: () => void;
  onSave: (next: AppSettings) => Promise<void>;
  onClose: () => void;
}

type TabKey = "audio" | "hotkeys" | "general";

const HOTKEY_ACTIONS: HotkeyAction[] = [
  "save_buffer",
  "toggle_continuous_recording",
  "toggle_pause_buffer",
  "quick_note",
];

export const SettingsModal: React.FC<SettingsModalProps> = ({
  settings,
  devices,
  engineState,
  telemetry,
  micMonitoring,
  availableUpdateVersion,
  installingUpdate,
  onToggleMonitoring,
  onLiveGainPreview,
  onLiveVoiceEnhancePreview,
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
  const [testingAction, setTestingAction] = useState<HotkeyAction | null>(null);
  const [errorMsg, setErrorMsg] = useState<string | null>(null);
  const [saving, setSaving] = useState(false);
  const [appVersion, setAppVersion] = useState("0.1.0");
  const [checkingUpdate, setCheckingUpdate] = useState(false);
  const [updateCheckMsg, setUpdateCheckMsg] = useState<string | null>(null);

  useEffect(() => {
    void voxApi.getAppVersion().then(setAppVersion);
  }, []);

  // Automatically disable mic monitoring when closing Settings to prevent accidental feedback
  useEffect(() => {
    return () => {
      void voxApi.setMicMonitoring(false);
    };
  }, []);

  const isContinuous = engineState === "continuous_recording";
  const signal = describeSignalLevel(
    telemetry.meter.peak_db,
    telemetry.meter.clipped,
    telemetry.state === "paused"
  );
  const activeSegments = Math.round(
    Math.max(0, Math.min(16, ((telemetry.meter.peak_db + 48) / 48) * 16))
  );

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
        if (e.target === e.currentTarget && !testingAction) onClose();
      }}
    >
      <div className="modal-card">
        <div className="modal-header">
          <h2>Configurações</h2>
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
            Microfone e Tempo
          </button>
          <button
            type="button"
            className={`modal-tab ${tab === "hotkeys" ? "active" : ""}`}
            onClick={() => setTab("hotkeys")}
          >
            Teclas de Atalho
          </button>
          <button
            type="button"
            className={`modal-tab ${tab === "general" ? "active" : ""}`}
            onClick={() => setTab("general")}
          >
            Geral
          </button>
        </div>

        <div className="modal-body">
          {errorMsg && <div className="modal-error">{errorMsg}</div>}

          {tab === "audio" && (
            <>
              <div className="field-group">
                <label className="field-label" htmlFor="cfg-mic-select">
                  <span>Qual microfone usar</span>
                  {isContinuous && (
                    <span style={{ color: "var(--accent-amber)", fontSize: "11px" }}>
                      Encerre a reunião para trocar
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
                      {d.name}
                    </option>
                  ))}
                </select>
              </div>

              {/* Real-time Mic Listen + Live Signal Calibration */}
              <div className="mic-calibrate-box">
                <div className="mic-calibrate-top">
                  <div>
                    <div className="field-label">Testar microfone ao vivo</div>
                    <div className="field-help">
                      Ouça sua voz em tempo real enquanto ajusta o volume (use
                      fones para evitar microfonia).
                    </div>
                  </div>
                  <button
                    type="button"
                    className={`icon-btn monitor-btn ${
                      micMonitoring ? "active" : ""
                    }`}
                    onClick={onToggleMonitoring}
                  >
                    <Headphones size={14} />
                    <span>
                      {micMonitoring ? "Parar de ouvir" : "Ouvir microfone"}
                    </span>
                  </button>
                </div>

                <div className="fraps-vu-row" style={{ marginTop: "8px" }}>
                  <div className="vu-bars compact-vu">
                    {Array.from({ length: 16 }).map((_, idx) => {
                      const on =
                        telemetry.state !== "paused" && idx < activeSegments;
                      const cls = !on
                        ? "vu-seg"
                        : idx >= 14
                        ? "vu-seg on-red"
                        : idx >= 11
                        ? "vu-seg on-amber"
                        : "vu-seg on-green";
                      return <div key={idx} className={cls} />;
                    })}
                  </div>
                  <span className={`signal-tag ${signal.tone}`}>
                    {signal.label}
                  </span>
                </div>
              </div>

              <div className="field-group">
                <div className="field-label">
                  <span>Volume do Microfone</span>
                  <span className="mono">{formatMicVolumeLabel(draft.gain_db)}</span>
                </div>
                <input
                  type="range"
                  min={-12}
                  max={30}
                  step={0.5}
                  value={draft.gain_db}
                  onChange={(e) => {
                    const val = parseFloat(e.target.value);
                    setDraft((p) => ({ ...p, gain_db: val }));
                    onLiveGainPreview(val);
                  }}
                />
                <span className="field-help">
                  Aumente se as pessoas na sala estiverem longe do notebook.
                </span>
              </div>

              <div className="toggle-row">
                <div>
                  <div className="field-label">Melhorar voz (IA)</div>
                  <div className="field-help">
                    Limpa ruídos de fundo com IA local, nivela automaticamente
                    quem está longe do microfone e realça a clareza da voz.
                    Teste ao vivo usando o botão <strong>Ouvir</strong> acima.
                  </div>
                </div>
                <button
                  type="button"
                  role="switch"
                  aria-checked={draft.voice_enhance}
                  className={`switch ${draft.voice_enhance ? "checked" : ""}`}
                  onClick={() => {
                    const nextVal = !draft.voice_enhance;
                    setDraft((p) => ({ ...p, voice_enhance: nextVal }));
                    onLiveVoiceEnhancePreview(nextVal);
                  }}
                />
              </div>

              <div className="toggle-row">
                <div>
                  <div className="field-label">Evitar voz estourada</div>
                  <div className="field-help">
                    Protege automaticamente o áudio quando alguém fala muito alto
                    perto do microfone.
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
                  <div className="field-label">Reduzir ruído de fundo</div>
                  <div className="field-help">
                    Diminui sons graves de ar-condicionado, ventilador do
                    notebook e batidas na mesa.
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
                  <span>Tempo salvo no Highlight</span>
                  <span className="mono">{draft.buffer_minutes} minutos</span>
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
                  Sempre que você salvar um Highlight, os últimos{" "}
                  {draft.buffer_minutes} minutos serão gravados no arquivo.
                </span>
              </div>

              <div className="field-group">
                <label className="field-label" htmlFor="cfg-audio-format">
                  Formato do arquivo de áudio
                </label>
                <select
                  id="cfg-audio-format"
                  className="field-select"
                  value={draft.audio_format}
                  onChange={(e) =>
                    setDraft((p) => ({
                      ...p,
                      audio_format: e.target.value === "wav" ? "wav" : "mp3",
                    }))
                  }
                >
                  <option value="mp3">
                    MP3 — Leve e ideal para IAs (~0,5 MB/min · Recomendado)
                  </option>
                  <option value="wav">
                    WAV — Sem compressão (~5,5 MB/min)
                  </option>
                </select>
                <span className="field-help">
                  MP3 64 kbps mono mantém a voz nítida, ocupa 12× menos espaço e
                  funciona em todas as IAs (Gemini, Antigravity, ChatGPT) e no Windows.
                </span>
              </div>

              <div className="field-group">
                <label className="field-label" htmlFor="cfg-output-dir">
                  Pasta onde salvar os arquivos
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
                Clique em um atalho para escolher outra tecla. Você pode usar
                teclas únicas pouco usadas (como <strong>Calculadora</strong>,{" "}
                <strong>Num Lock</strong>, <strong>Pause</strong> ou{" "}
                <strong>F1–F12</strong>) ou combinações com Ctrl/Alt.
              </div>

              {HOTKEY_ACTIONS.map((action) => (
                <div key={action} className="hotkey-row">
                  <div>
                    <div className="field-label">
                      {HOTKEY_METADATA[action].label}
                    </div>
                    <div className="field-help">
                      {HOTKEY_METADATA[action].description}
                    </div>
                  </div>
                  <button
                    type="button"
                    className="hotkey-capture-btn"
                    onClick={() => {
                      setErrorMsg(null);
                      setTestingAction(action);
                    }}
                  >
                    <Keyboard size={12} style={{ marginRight: "6px", verticalAlign: "-1px" }} />
                    {formatHotkeyLabel(draft.hotkeys[action])}
                  </button>
                </div>
              ))}
            </>
          )}

          {tab === "general" && (
            <>
              <div className="toggle-row">
                <div>
                  <div className="field-label">Iniciar junto com o Windows</div>
                  <div className="field-help">
                    Liga automaticamente com o computador, já em segundo plano
                    perto do relógio.
                  </div>
                </div>
                <button
                  type="button"
                  role="switch"
                  aria-checked={draft.auto_start}
                  className={`switch ${draft.auto_start ? "checked" : ""}`}
                  onClick={() =>
                    setDraft((p) => ({ ...p, auto_start: !p.auto_start }))
                  }
                />
              </div>

              <div className="toggle-row">
                <div>
                  <div className="field-label">
                    Continuar rodando ao fechar a janela
                  </div>
                  <div className="field-help">
                    Mantém o VoxBuffer ativo perto do relógio do Windows para
                    não perder nenhum momento.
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
                  <div className="field-label">Som discreto de confirmação</div>
                  <div className="field-help">
                    Emite um aviso sonoro bem suave ao salvar um Highlight ou
                    iniciar uma reunião.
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
                  Aparência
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
                  <option value="dark">Escuro</option>
                  <option value="light">Claro</option>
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
                        : "Verifica automaticamente se há novas versões disponíveis.")}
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
                          setUpdateCheckMsg(`Versão v${res.version} encontrada!`);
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
              {saving ? "Salvando..." : "Salvar"}
            </button>
          </div>
        </div>
      </div>

      {testingAction && (
        <KeyTesterModal
          actionLabel={HOTKEY_METADATA[testingAction].label}
          currentAccelerator={draft.hotkeys[testingAction]}
          usedByOthers={HOTKEY_ACTIONS.filter((a) => a !== testingAction).map(
            (a) => ({
              accelerator: draft.hotkeys[a],
              label: HOTKEY_METADATA[a].label,
            })
          )}
          onConfirm={(nextAccel) => {
            setDraft((prev) => ({
              ...prev,
              hotkeys: {
                ...prev.hotkeys,
                [testingAction]: nextAccel,
              },
            }));
            setTestingAction(null);
          }}
          onClose={() => setTestingAction(null)}
        />
      )}
    </div>
  );
};
