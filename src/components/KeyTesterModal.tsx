import React, { useEffect, useRef, useState } from "react";
import { AlertCircle, Check, Keyboard, X } from "lucide-react";
import { voxApi } from "../services/api";
import { KeyTestedPayload } from "../types/voxbuffer";
import { formatHotkeyLabel, normalizeHotkeyFromEvent } from "../utils/format";

interface KeyTesterModalProps {
  actionLabel: string;
  currentAccelerator: string;
  usedByOthers: Array<{ accelerator: string; label: string }>;
  onConfirm: (nextAccelerator: string) => void;
  onClose: () => void;
}

export const KeyTesterModal: React.FC<KeyTesterModalProps> = ({
  actionLabel,
  currentAccelerator,
  usedByOthers,
  onConfirm,
  onClose,
}) => {
  const [tested, setTested] = useState<KeyTestedPayload | null>(null);
  const [errorReason, setErrorReason] = useState<string | null>(null);
  const [pressCount, setPressCount] = useState(0);
  const [flashKey, setFlashKey] = useState(0);
  const lastNativeTsRef = useRef(0);

  useEffect(() => {
    let unlisten: (() => void) | null = null;
    void voxApi.suspendHotkeys(true);
    void voxApi.setKeyTesterActive(true);

    // Native Win32 hook captures OS-intercepted keys like Calculator (VK_LAUNCH_APP2) & NumLock
    void voxApi
      .onKeyTested((payload) => {
        lastNativeTsRef.current = Date.now();
        setFlashKey((k) => k + 1);
        setPressCount((c) => c + 1);
        if (!payload.allowed) {
          setTested(null);
          setErrorReason(
            `"${payload.label}" precisa ser combinada com Ctrl, Alt ou Shift para não atrapalhar sua digitação.`
          );
          return;
        }
        const dup = usedByOthers.find(
          (u) => u.accelerator === payload.accelerator
        );
        if (dup) {
          setTested(payload);
          setErrorReason(`Essa tecla já está em uso por "${dup.label}".`);
          return;
        }
        setErrorReason(null);
        setTested(payload);
      })
      .then((fn) => {
        unlisten = fn;
      });

    // WebView fallback listener (deduplicates if native Win32 hook already handled this keypress)
    const onKeyDown = (e: KeyboardEvent) => {
      if (
        e.code === "Escape" &&
        !e.ctrlKey &&
        !e.altKey &&
        !e.shiftKey &&
        !e.metaKey
      ) {
        e.preventDefault();
        onClose();
        return;
      }

      if (Date.now() - lastNativeTsRef.current < 80) {
        e.preventDefault();
        return;
      }

      e.preventDefault();
      e.stopPropagation();

      const res = normalizeHotkeyFromEvent(e);
      setFlashKey((k) => k + 1);
      setPressCount((c) => c + 1);

      if (!res.ok) {
        setTested(null);
        setErrorReason(res.reason);
        return;
      }

      const dup = usedByOthers.find((u) => u.accelerator === res.accelerator);
      const nextPayload: KeyTestedPayload = {
        accelerator: res.accelerator,
        label: res.label,
        allowed: true,
        warning: res.warning,
      };
      setTested(nextPayload);
      setErrorReason(
        dup ? `Essa tecla já está em uso por "${dup.label}".` : null
      );
    };

    window.addEventListener("keydown", onKeyDown, { capture: true });
    return () => {
      window.removeEventListener("keydown", onKeyDown, { capture: true });
      unlisten?.();
      void voxApi.setKeyTesterActive(false);
      void voxApi.suspendHotkeys(false);
    };
  }, [onClose, usedByOthers]);

  const canConfirm = Boolean(tested && tested.allowed && !errorReason);

  return (
    <div
      className="modal-backdrop"
      style={{ zIndex: 140 }}
      role="dialog"
      aria-modal="true"
      aria-label="Escolher tecla de atalho"
      onClick={(e) => {
        if (e.target === e.currentTarget) onClose();
      }}
    >
      <div className="modal-card" style={{ maxWidth: "440px" }}>
        <div className="modal-header">
          <div style={{ display: "flex", alignItems: "center", gap: "8px" }}>
            <Keyboard size={17} color="var(--accent-amber)" />
            <h2>Escolher tecla de atalho</h2>
          </div>
          <button
            type="button"
            className="icon-btn icon-only"
            aria-label="Fechar"
            onClick={onClose}
          >
            <X size={16} />
          </button>
        </div>

        <div className="modal-body" style={{ gap: "14px" }}>
          <div style={{ fontSize: "13px", color: "var(--text-secondary)" }}>
            Ação:{" "}
            <strong style={{ color: "var(--text-primary)" }}>
              {actionLabel}
            </strong>
            <div
              style={{
                fontSize: "11.5px",
                color: "var(--text-muted)",
                marginTop: "2px",
              }}
            >
              Atalho atual:{" "}
              <span className="mono">{formatHotkeyLabel(currentAccelerator)}</span>
            </div>
          </div>

          <div
            key={flashKey}
            className={`key-tester-stage ${
              errorReason ? "invalid" : tested ? "valid" : ""
            }`}
          >
            {tested ? (
              <>
                <span className="key-tester-preview mono">{tested.label}</span>
                <span className="key-tester-sub">
                  {errorReason
                    ? "Escolha outra tecla"
                    : `Tecla detectada (${pressCount}x) — clique em Confirmar para salvar`}
                </span>
              </>
            ) : (
              <>
                <span className="key-tester-placeholder">
                  Aperte a tecla desejada no teclado...
                </span>
                <span className="key-tester-sub">
                  Aceita teclas únicas como <strong>Calculadora</strong>,{" "}
                  <strong>Num Lock</strong>, <strong>Pause</strong>,{" "}
                  <strong>Insert</strong>, <strong>F1–F12</strong> ou combinações
                  com Ctrl/Alt.
                </span>
              </>
            )}
          </div>

          {errorReason && (
            <div
              className="modal-error"
              style={{ display: "flex", gap: "8px", alignItems: "center" }}
            >
              <AlertCircle size={15} style={{ flexShrink: 0 }} />
              <span>{errorReason}</span>
            </div>
          )}

          {!errorReason && tested?.warning && (
            <div
              style={{
                padding: "8px 10px",
                borderRadius: "8px",
                background: "var(--accent-amber-soft)",
                color: "var(--accent-amber)",
                fontSize: "12px",
              }}
            >
              {tested.warning}
            </div>
          )}
        </div>

        <div className="modal-footer">
          <span style={{ fontSize: "11.5px", color: "var(--text-muted)" }}>
            Esc para cancelar
          </span>
          <div className="modal-footer-right">
            <button type="button" className="btn-secondary" onClick={onClose}>
              Cancelar
            </button>
            <button
              type="button"
              className="btn-primary"
              disabled={!canConfirm}
              onClick={() => {
                if (canConfirm && tested) {
                  onConfirm(tested.accelerator);
                }
              }}
              style={{ display: "inline-flex", alignItems: "center", gap: "6px" }}
            >
              <Check size={14} />
              <span>Confirmar tecla</span>
            </button>
          </div>
        </div>
      </div>
    </div>
  );
};
