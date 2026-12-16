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

export function formatDb(db: number): string {
  if (!Number.isFinite(db) || db <= -59.5) {
    return "-∞ dB";
  }
  const sign = db > 0 ? "+" : "";
  return `${sign}${db.toFixed(1)} dB`;
}

/** Converts gain in dB (-12..+30) to an intuitive percentage (0%..200%, 0dB = 100%). */
export function formatMicVolumeLabel(gainDb: number): string {
  const sign = gainDb > 0 ? "+" : "";
  if (Math.abs(gainDb) < 0.25) return "Normal";
  return `${sign}${gainDb.toFixed(0)} dB`;
}

export function describeSignalLevel(
  peakDb: number,
  clipped: boolean,
  paused: boolean
): { label: string; tone: "muted" | "low" | "good" | "high" } {
  if (paused) return { label: "Pausado", tone: "muted" };
  if (clipped || peakDb >= -2) return { label: "Muito alto", tone: "high" };
  if (peakDb >= -26) return { label: "Voz ideal", tone: "good" };
  if (peakDb > -52) return { label: "Baixo", tone: "low" };
  return { label: "Silêncio", tone: "muted" };
}

export function estimateBufferRamMb(
  bufferMinutes: number,
  sampleRate = 48_000
): number {
  const clampedMin = Math.max(1, Math.min(60, bufferMinutes));
  const bytes = clampedMin * 60 * sampleRate * 2;
  return Math.round((bytes / (1024 * 1024)) * 10) / 10;
}

const FRIENDLY_KEY_LABELS: Record<string, string> = {
  LaunchApp2: "Tecla Calculadora",
  LaunchApp1: "Meu Computador",
  LaunchMail: "Tecla E-mail",
  BrowserHome: "Tecla Início",
  BrowserSearch: "Tecla Busca",
  NumLock: "Num Lock",
  ScrollLock: "Scroll Lock",
  Pause: "Pause",
  Insert: "Insert",
  PrintScreen: "Print Screen",
  AudioVolumeMute: "Mudo",
  AudioVolumeDown: "Volume -",
  AudioVolumeUp: "Volume +",
  MediaPlayPause: "Play / Pause",
  MediaStop: "Stop",
  MediaTrackNext: "Próxima Faixa",
  MediaTrackPrevious: "Faixa Anterior",
  Numpad0: "Num 0",
  Numpad1: "Num 1",
  Numpad2: "Num 2",
  Numpad3: "Num 3",
  Numpad4: "Num 4",
  Numpad5: "Num 5",
  Numpad6: "Num 6",
  Numpad7: "Num 7",
  Numpad8: "Num 8",
  Numpad9: "Num 9",
  NumpadAdd: "Num +",
  NumpadSubtract: "Num -",
  NumpadMultiply: "Num *",
  NumpadDivide: "Num /",
  NumpadDecimal: "Num ,",
  Space: "Espaço",
  Super: "Win",
};

export function formatHotkeyLabel(accelerator: string): string {
  if (!accelerator) return "Sem tecla";
  return accelerator
    .split("+")
    .map((part) => {
      const p = part.trim();
      return FRIENDLY_KEY_LABELS[p] ?? p;
    })
    .join(" + ");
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

const SINGLE_KEY_ALLOWED = new Set([
  "NumLock",
  "ScrollLock",
  "Pause",
  "Insert",
  "PrintScreen",
  "LaunchApp1",
  "LaunchApp2",
  "LaunchMail",
  "BrowserHome",
  "BrowserSearch",
  "AudioVolumeMute",
  "AudioVolumeDown",
  "AudioVolumeUp",
  "MediaPlayPause",
  "MediaStop",
  "MediaTrackNext",
  "MediaTrackPrevious",
  "Numpad0",
  "Numpad1",
  "Numpad2",
  "Numpad3",
  "Numpad4",
  "Numpad5",
  "Numpad6",
  "Numpad7",
  "Numpad8",
  "Numpad9",
  "NumpadAdd",
  "NumpadSubtract",
  "NumpadMultiply",
  "NumpadDivide",
  "NumpadDecimal",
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
    NumLock: "NumLock",
    ScrollLock: "ScrollLock",
    LaunchApp2: "LaunchApp2",
    LaunchCalculator: "LaunchApp2",
    LaunchApp1: "LaunchApp1",
    LaunchMail: "LaunchMail",
    BrowserHome: "BrowserHome",
    BrowserSearch: "BrowserSearch",
    AudioVolumeMute: "AudioVolumeMute",
    AudioVolumeDown: "AudioVolumeDown",
    AudioVolumeUp: "AudioVolumeUp",
    MediaPlayPause: "MediaPlayPause",
    MediaStop: "MediaStop",
    MediaTrackNext: "MediaTrackNext",
    MediaTrackPrevious: "MediaTrackPrevious",
    NumpadAdd: "NumpadAdd",
    NumpadSubtract: "NumpadSubtract",
    NumpadMultiply: "NumpadMultiply",
    NumpadDivide: "NumpadDivide",
    NumpadDecimal: "NumpadDecimal",
  };

  if (codeMap[code]) {
    return codeMap[code];
  }

  if (key === "LaunchApplication2" || key === "Calculator") {
    return "LaunchApp2";
  }

  if (key.length === 1 && /^[a-zA-Z0-9]$/.test(key)) {
    return key.toUpperCase();
  }

  return null;
}

export function normalizeHotkeyFromEvent(
  e: KeyboardEventLike
):
  | { ok: true; accelerator: string; label: string; warning: string | null }
  | { ok: false; reason: string; label?: string } {
  const token = mapKeyCodeToToken(e.code, e.key);
  if (!token) {
    return {
      ok: false,
      reason: "Pressione uma tecla principal ou especial (ex.: F9, Num Lock, Calculadora).",
    };
  }

  const parts: string[] = [];
  if (e.ctrlKey) parts.push("Ctrl");
  if (e.altKey) parts.push("Alt");
  if (e.shiftKey) parts.push("Shift");
  if (e.metaKey) parts.push("Super");

  const isFn = /^F([1-9]|1[0-9]|2[0-4])$/.test(token);
  const singleOk = isFn || SINGLE_KEY_ALLOWED.has(token);

  if (parts.length === 0 && !singleOk) {
    return {
      ok: false,
      label: formatHotkeyLabel(token),
      reason:
        "Para letras ou números normais, combine com Ctrl, Alt ou Shift (ou escolha uma tecla especial como Calculadora, Num Lock, Pause ou F1–F24).",
    };
  }

  parts.push(token);
  const accelerator = parts.join("+");
  const warning =
    token === "NumLock" && parts.length === 1
      ? "Funciona como atalho global; no teclado do notebook o LED do Num Lock ainda pode alternar."
      : null;

  return {
    ok: true,
    accelerator,
    label: formatHotkeyLabel(accelerator),
    warning,
  };
}
