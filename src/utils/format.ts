export function formatClock(seconds: number): string {
  const safe = Number.isFinite(seconds) ? Math.max(0, Math.floor(seconds)) : 0;
  const hrs = Math.floor(safe / 3600);
  const mins = Math.floor((safe % 3600) / 60);
  const secs = safe % 60;
  const pad = (n: number) => String(n).padStart(2, "0");
  if (hrs > 0) {
    return `${pad(hrs)}:${pad(mins)}:${pad(secs)}`;
  }
  return `${pad(mins)}:${pad(secs)}`;
}

export function formatClockPrecise(seconds: number): string {
  const safe = Number.isFinite(seconds) ? Math.max(0, seconds) : 0;
  const base = formatClock(safe);
  const tenths = Math.floor((safe % 1) * 10);
  return `${base}.${tenths}`;
}

export function formatDateShort(isoString: string): string {
  const d = new Date(isoString);
  if (Number.isNaN(d.getTime())) {
    return isoString;
  }
  const day = String(d.getDate()).padStart(2, "0");
  const month = String(d.getMonth() + 1).padStart(2, "0");
  const hour = String(d.getHours()).padStart(2, "0");
  const min = String(d.getMinutes()).padStart(2, "0");
  return `${day}/${month} · ${hour}:${min}`;
}

export function estimateBufferRamMb(
  bufferMinutes: number,
  sampleRate = 48_000
): number {
  const clampedMin = Math.max(1, Math.min(60, bufferMinutes));
  const bytes = clampedMin * 60 * sampleRate * 2; // mono 16-bit PCM
  return Math.round((bytes / (1024 * 1024)) * 10) / 10;
}

export function formatDb(db: number): string {
  if (!Number.isFinite(db) || db <= -59.5) {
    return "-∞ dB";
  }
  const sign = db > 0 ? "+" : "";
  return `${sign}${db.toFixed(1)} dB`;
}

export interface KeyboardEventLike {
  ctrlKey: boolean;
  altKey: boolean;
  shiftKey: boolean;
  metaKey: boolean;
  code: string;
  key: string;
}

const MODIFIER_CODES = new Set([
  "ControlLeft",
  "ControlRight",
  "AltLeft",
  "AltRight",
  "ShiftLeft",
  "ShiftRight",
  "MetaLeft",
  "MetaRight",
  "OSLeft",
  "OSRight",
]);

export function mapKeyCodeToToken(code: string, key: string): string | null {
  if (MODIFIER_CODES.has(code)) {
    return null;
  }

  if (/^Key[A-Z]$/.test(code)) {
    return code.slice(3);
  }
  if (/^Digit[0-9]$/.test(code)) {
    return code.slice(5);
  }
  if (/^F([1-9]|1[0-9]|2[0-4])$/.test(code)) {
    return code;
  }
  if (/^Numpad[0-9]$/.test(code)) {
    return code;
  }

  const codeMap: Record<string, string> = {
    Space: "Space",
    Enter: "Enter",
    NumpadEnter: "Enter",
    Tab: "Tab",
    Backspace: "Backspace",
    Escape: "Escape",
    Insert: "Insert",
    Delete: "Delete",
    Home: "Home",
    End: "End",
    PageUp: "PageUp",
    PageDown: "PageDown",
    ArrowUp: "Up",
    ArrowDown: "Down",
    ArrowLeft: "Left",
    ArrowRight: "Right",
    Comma: "Comma",
    Period: "Period",
    Slash: "Slash",
    Backslash: "Backslash",
    Minus: "Minus",
    Equal: "Equal",
    Pause: "Pause",
    PrintScreen: "PrintScreen",
  };

  if (codeMap[code]) {
    return codeMap[code];
  }

  if (key.length === 1 && /^[a-zA-Z0-9]$/.test(key)) {
    return key.toUpperCase();
  }

  return null;
}

export function normalizeHotkeyFromEvent(
  e: KeyboardEventLike
): { ok: true; accelerator: string } | { ok: false; reason: string } {
  const token = mapKeyCodeToToken(e.code, e.key);
  if (!token) {
    return { ok: false, reason: "Pressione uma tecla principal além dos modificadores." };
  }

  const parts: string[] = [];
  if (e.ctrlKey) parts.push("Ctrl");
  if (e.altKey) parts.push("Alt");
  if (e.shiftKey) parts.push("Shift");
  if (e.metaKey) parts.push("Super");

  const isFn = /^F([1-9]|1[0-9]|2[0-4])$/.test(token);
  if (parts.length === 0 && !isFn) {
    return {
      ok: false,
      reason: "Combine com Ctrl, Alt, Shift ou Super (ou use F1–F24).",
    };
  }

  parts.push(token);
  return { ok: true, accelerator: parts.join("+") };
}

export function buildHotkeyFromEvent(e: KeyboardEventLike): string | null {
  const res = normalizeHotkeyFromEvent(e);
  return res.ok ? res.accelerator : null;
}
