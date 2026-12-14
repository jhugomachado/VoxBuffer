import { describe, expect, it } from "vitest";
import {
  estimateBufferRamMb,
  formatClock,
  formatDb,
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

describe("formatDb", () => {
  it("shows -∞ dB at noise floor and formatted values above", () => {
    expect(formatDb(-60)).toBe("-∞ dB");
    expect(formatDb(6)).toBe("+6.0 dB");
    expect(formatDb(-12.34)).toBe("-12.3 dB");
  });
});

describe("normalizeHotkeyFromEvent", () => {
  it("normalizes modifier+key using physical key code", () => {
    expect(
      normalizeHotkeyFromEvent({
        ctrlKey: true,
        altKey: true,
        shiftKey: false,
        metaKey: false,
        code: "KeyB",
        key: "b",
      })
    ).toEqual({ ok: true, accelerator: "Ctrl+Alt+B" });
  });

  it("allows bare function keys F1..F24", () => {
    expect(
      normalizeHotkeyFromEvent({
        ctrlKey: false,
        altKey: false,
        shiftKey: false,
        metaKey: false,
        code: "F9",
        key: "F9",
      })
    ).toEqual({ ok: true, accelerator: "F9" });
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

  it("ignores modifier-only presses", () => {
    const res = normalizeHotkeyFromEvent({
      ctrlKey: true,
      altKey: false,
      shiftKey: false,
      metaKey: false,
      code: "ControlLeft",
      key: "Control",
    });
    expect(res.ok).toBe(false);
  });
});
