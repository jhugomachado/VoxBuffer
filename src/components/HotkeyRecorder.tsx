import React, { useEffect, useState } from "react";
import { voxApi } from "../services/api";
import { normalizeHotkeyFromEvent } from "../utils/format";

interface HotkeyRecorderProps {
  value: string;
  onChange: (nextAccelerator: string) => void;
  onError?: (msg: string | null) => void;
}

export const HotkeyRecorder: React.FC<HotkeyRecorderProps> = ({
  value,
  onChange,
  onError,
}) => {
  const [recording, setRecording] = useState(false);

  useEffect(() => {
    if (!recording) return;

    void voxApi.suspendHotkeys(true);

    const handleKeyDown = (e: KeyboardEvent) => {
      e.preventDefault();
      e.stopPropagation();

      if (e.code === "Escape" && !e.ctrlKey && !e.altKey && !e.shiftKey && !e.metaKey) {
        setRecording(false);
        onError?.(null);
        return;
      }

      const result = normalizeHotkeyFromEvent(e);
      if (!result.ok) {
        onError?.(result.reason);
        return;
      }

      onError?.(null);
      onChange(result.accelerator);
      setRecording(false);
    };

    const handleBlur = () => setRecording(false);

    window.addEventListener("keydown", handleKeyDown, { capture: true });
    window.addEventListener("blur", handleBlur);
    return () => {
      window.removeEventListener("keydown", handleKeyDown, { capture: true });
      window.removeEventListener("blur", handleBlur);
      void voxApi.suspendHotkeys(false);
    };
  }, [recording, onChange, onError]);

  return (
    <button
      type="button"
      className={`hotkey-capture-btn ${recording ? "recording" : ""}`}
      onClick={() => {
        onError?.(null);
        setRecording((prev) => !prev);
      }}
      title="Clique e pressione a combinação de teclas desejada (Esc para cancelar)"
    >
      {recording ? "Pressione o atalho..." : value}
    </button>
  );
};
