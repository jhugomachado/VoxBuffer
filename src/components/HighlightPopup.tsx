import React, { useEffect, useState } from "react";
import { CheckCircle2, FolderOpen, X } from "lucide-react";
import { voxApi } from "../services/api";
import { HighlightPopupPayload } from "../types/voxbuffer";
import { formatClock } from "../utils/format";

interface HighlightPopupProps {
  /** Provided when rendered inline in browser preview; omitted when rendered as standalone Tauri window. */
  inlinePayload?: HighlightPopupPayload | null;
  onDismissInline?: () => void;
}

const AUTO_CLOSE_MS = 7500;

export const HighlightPopup: React.FC<HighlightPopupProps> = ({
  inlinePayload,
  onDismissInline,
}) => {
  const isStandalone = inlinePayload === undefined;
  const [payload, setPayload] = useState<HighlightPopupPayload | null>(
    inlinePayload ?? null
  );
  const [hovered, setHovered] = useState(false);

  useEffect(() => {
    if (!isStandalone) {
      setPayload(inlinePayload ?? null);
      return;
    }

    document.documentElement.setAttribute("data-theme", "dark");
    let unlisten: (() => void) | null = null;
    void voxApi.getLastHighlightPopup().then((p) => {
      if (p) setPayload(p);
    });
    void voxApi.onHighlightPopup((next) => setPayload(next)).then((fn) => {
      unlisten = fn;
    });

    return () => {
      unlisten?.();
    };
  }, [isStandalone, inlinePayload]);

  const dismiss = () => {
    if (isStandalone) {
      void voxApi.closeCurrentWindow();
    } else {
      onDismissInline?.();
    }
  };

  useEffect(() => {
    if (!payload || hovered) return;
    const timer = window.setTimeout(() => {
      dismiss();
    }, AUTO_CLOSE_MS);
    return () => window.clearTimeout(timer);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [payload?.seq, hovered]);

  if (!payload) return null;

  return (
    <div
      className={`highlight-popup-card ${isStandalone ? "standalone" : "inline"}`}
      onMouseEnter={() => setHovered(true)}
      onMouseLeave={() => setHovered(false)}
      role="status"
      aria-live="polite"
    >
      <div className="popup-top">
        <div className="popup-title-row">
          <CheckCircle2 size={17} color="var(--accent-emerald)" />
          <span className="popup-title">Highlight salvo</span>
          <span className="popup-dur mono">{formatClock(payload.duration_sec)}</span>
        </div>
        <button
          type="button"
          className="row-action-btn"
          aria-label="Fechar aviso"
          onClick={dismiss}
        >
          <X size={14} />
        </button>
      </div>

      <div className="popup-file" title={payload.file_name}>
        {payload.file_name}
      </div>
      <div className="popup-folder" title={payload.folder_path}>
        {payload.folder_path}
      </div>

      <div className="popup-actions">
        <button
          type="button"
          className="popup-open-btn"
          onClick={() => {
            void voxApi.revealFileInExplorer(payload.file_path);
            dismiss();
          }}
        >
          <FolderOpen size={13} />
          <span>Abrir local do arquivo</span>
        </button>
        <button type="button" className="popup-close-btn" onClick={dismiss}>
          Fechar
        </button>
      </div>
    </div>
  );
};
