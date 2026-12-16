import { describe, expect, it } from "vitest";
import {
  describeSignalLevel,
  estimateBufferRamMb,
  formatClock,
  formatDb,
  formatHotkeyLabel,
  normalizeHotkeyFromEvent,
} from "./format";

describe("formatClock", () => {
  it("formats minutes and seconds under one hour", () => {
    expect(formatClock(0)).toBe("00:00");
    expect(formatClock(75.9)).toBe("01:15");
    expect(formatClock(3599)).toBe("59:59");
  });

  it("formats hours when >= 3600s", () => {
    expect(formatClock(3661)).toBe("01:01:01");
  });
});

describe("estimateBufferRamMb", () => {
  it("estimates ~27.5 MiB for 5 minutes mono 16-bit 48kHz", () => {
    expect(estimateBufferRamMb(5, 48_000)).toBe(27.5);
  });
});

describe("formatDb & signal level", () => {
  it("shows -∞ dB at noise floor and friendly labels", () => {
    expect(formatDb(-60)).toBe("-∞ dB");
    expect(formatDb(6)).toBe("+6.0 dB");
    expect(describeSignalLevel(-18, false, false).label).toBe("Voz ideal");
    expect(describeSignalLevel(-1, true, false).label).toBe("Muito alto");
  });
});

describe("normalizeHotkeyFromEvent & friendly labels", () => {
  it("normalizes modifier+key using physical key code", () => {
    const res = normalizeHotkeyFromEvent({
      ctrlKey: true,
      altKey: true,
      shiftKey: false,
      metaKey: false,
      code: "KeyB",
      key: "b",
    });
    expect(res.ok).toBe(true);
    if (res.ok) {
      expect(res.accelerator).toBe("Ctrl+Alt+B");
      expect(res.label).toBe("Ctrl + Alt + B");
    }
  });

  it("allows standalone special keys like NumLock, Calculator, and F9", () => {
    const calc = normalizeHotkeyFromEvent({
      ctrlKey: false,
      altKey: false,
      shiftKey: false,
      metaKey: false,
      code: "LaunchApp2",
      key: "LaunchApplication2",
    });
    expect(calc.ok).toBe(true);
    if (calc.ok) {
      expect(calc.accelerator).toBe("LaunchApp2");
      expect(calc.label).toBe("Tecla Calculadora");
    }

    const numlock = normalizeHotkeyFromEvent({
      ctrlKey: false,
      altKey: false,
      shiftKey: false,
      metaKey: false,
      code: "NumLock",
      key: "NumLock",
    });
    expect(numlock.ok).toBe(true);
    expect(formatHotkeyLabel("NumLock")).toBe("Num Lock");
  });

  it("rejects bare letter keys without modifier", () => {
    const res = normalizeHotkeyFromEvent({
      ctrlKey: false,
      altKey: false,
      shiftKey: false,
      metaKey: false,
      code: "KeyA",
      key: "a",
    });
    expect(res.ok).toBe(false);
  });
});
