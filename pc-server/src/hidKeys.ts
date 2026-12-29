// Standard USB HID Keyboard Usage IDs (Page 0x07), matching pc-server/src-tauri/src/inject/send_input.rs

export const HID_MOD_CTRL = 1 << 0;
export const HID_MOD_SHIFT = 1 << 1;
export const HID_MOD_ALT = 1 << 2;
export const HID_MOD_WIN = 1 << 3;

export interface HidKeyOption {
  usage: number;
  label: string;
  domCode?: string;
}

export const HID_KEY_OPTIONS: HidKeyOption[] = [
  // Letters A-Z (0x04..0x1D)
  ...Array.from({ length: 26 }, (_, i) => {
    const ch = String.fromCharCode(65 + i);
    return { usage: 0x04 + i, label: ch, domCode: `Key${ch}` };
  }),
  // Digits 1-9, 0 (0x1E..0x27)
  ...Array.from({ length: 9 }, (_, i) => ({
    usage: 0x1e + i,
    label: String(i + 1),
    domCode: `Digit${i + 1}`,
  })),
  { usage: 0x27, label: "0", domCode: "Digit0" },
  // Common control & editing keys
  { usage: 0x28, label: "Enter", domCode: "Enter" },
  { usage: 0x29, label: "Esc", domCode: "Escape" },
  { usage: 0x2a, label: "Backspace", domCode: "Backspace" },
  { usage: 0x2b, label: "Tab", domCode: "Tab" },
  { usage: 0x2c, label: "Space", domCode: "Space" },
  { usage: 0x2d, label: "-", domCode: "Minus" },
  { usage: 0x2e, label: "=", domCode: "Equal" },
  { usage: 0x2f, label: "[", domCode: "BracketLeft" },
  { usage: 0x30, label: "]", domCode: "BracketRight" },
  { usage: 0x31, label: "\\", domCode: "Backslash" },
  { usage: 0x33, label: ";", domCode: "Semicolon" },
  { usage: 0x34, label: "'", domCode: "Quote" },
  { usage: 0x35, label: "`", domCode: "Backquote" },
  { usage: 0x36, label: ",", domCode: "Comma" },
  { usage: 0x37, label: ".", domCode: "Period" },
  { usage: 0x38, label: "/", domCode: "Slash" },
  // Function keys F1-F12 (0x3A..0x45)
  ...Array.from({ length: 12 }, (_, i) => ({
    usage: 0x3a + i,
    label: `F${i + 1}`,
    domCode: `F${i + 1}`,
  })),
  // Navigation & arrows
  { usage: 0x49, label: "Insert", domCode: "Insert" },
  { usage: 0x4a, label: "Home", domCode: "Home" },
  { usage: 0x4b, label: "PageUp", domCode: "PageUp" },
  { usage: 0x4c, label: "Delete", domCode: "Delete" },
  { usage: 0x4d, label: "End", domCode: "End" },
  { usage: 0x4e, label: "PageDown", domCode: "PageDown" },
  { usage: 0x4f, label: "Right", domCode: "ArrowRight" },
  { usage: 0x50, label: "Left", domCode: "ArrowLeft" },
  { usage: 0x51, label: "Down", domCode: "ArrowDown" },
  { usage: 0x52, label: "Up", domCode: "ArrowUp" },
];

const USAGE_TO_LABEL = new Map<number, string>(
  HID_KEY_OPTIONS.map((k) => [k.usage, k.label])
);
const DOM_CODE_TO_USAGE = new Map<string, number>(
  HID_KEY_OPTIONS.filter((k) => k.domCode).map((k) => [k.domCode!, k.usage])
);

export function domCodeToHidUsage(code: string): number | null {
  return DOM_CODE_TO_USAGE.get(code) ?? null;
}

export function formatShortcutCombo(modifiers: number, hidKeyCodes: number[]): string {
  const parts: string[] = [];
  if (modifiers & HID_MOD_CTRL) parts.push("Ctrl");
  if (modifiers & HID_MOD_SHIFT) parts.push("Shift");
  if (modifiers & HID_MOD_ALT) parts.push("Alt");
  if (modifiers & HID_MOD_WIN) parts.push("Win");
  for (const code of hidKeyCodes) {
    parts.push(USAGE_TO_LABEL.get(code) ?? `0x${code.toString(16).toUpperCase()}`);
  }
  return parts.length > 0 ? parts.join(" + ") : "—";
}
