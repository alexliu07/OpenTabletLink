import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import {
  AppWindow,
  ArrowDown,
  ArrowUp,
  ChevronDown,
  ChevronUp,
  CircleDot,
  Eraser,
  Fingerprint,
  Hand,
  Keyboard,
  PenTool,
  Plus,
  RotateCcw,
  Save,
  Trash2,
} from "lucide-react";
import {
  domCodeToHidUsage,
  formatShortcutCombo,
  HID_KEY_OPTIONS,
  HID_MOD_ALT,
  HID_MOD_CTRL,
  HID_MOD_SHIFT,
  HID_MOD_WIN,
} from "../hidKeys";
import type { Messages } from "../i18n";
import type {
  AppShortcutProfile,
  ServerStatusDto,
  ShortcutKeySpec,
  StylusButtonAction,
  StylusButtonSlot,
} from "../types";

const PHYSICAL_STYLUS_SLOTS: StylusButtonSlot[] = [
  "primary_button",
  "secondary_button",
  "tail_eraser",
];

const GESTURE_STYLUS_SLOTS: StylusButtonSlot[] = [
  "double_tap",
  "pinch",
  "slide_up",
  "slide_down",
];

const STYLUS_SLOTS: StylusButtonSlot[] = [
  ...PHYSICAL_STYLUS_SLOTS,
  ...GESTURE_STYLUS_SLOTS,
];

function slotIcon(slot: StylusButtonSlot) {
  switch (slot) {
    case "primary_button":
    case "secondary_button":
      return CircleDot;
    case "tail_eraser":
      return Eraser;
    case "double_tap":
      return Fingerprint;
    case "pinch":
      return Hand;
    case "slide_up":
      return ChevronUp;
    case "slide_down":
      return ChevronDown;
  }
}

const GENERAL_SHORTCUTS: ShortcutKeySpec[] = [
  { id: "esc", label: "Esc", modifiers: 0, hid_key_codes: [0x29], hold_mode: false },
  { id: "shift", label: "Shift", modifiers: HID_MOD_SHIFT, hid_key_codes: [], hold_mode: true },
  { id: "copy", label: "Copy", modifiers: HID_MOD_CTRL, hid_key_codes: [0x06], hold_mode: false },
  { id: "paste", label: "Paste", modifiers: HID_MOD_CTRL, hid_key_codes: [0x19], hold_mode: false },
  { id: "cut", label: "Cut", modifiers: HID_MOD_CTRL, hid_key_codes: [0x1b], hold_mode: false },
  { id: "save", label: "Save", modifiers: HID_MOD_CTRL, hid_key_codes: [0x16], hold_mode: false },
  { id: "undo", label: "Undo", modifiers: HID_MOD_CTRL, hid_key_codes: [0x1d], hold_mode: false },
  { id: "redo", label: "Redo", modifiers: HID_MOD_CTRL | HID_MOD_SHIFT, hid_key_codes: [0x1d], hold_mode: false },
  { id: "pen", label: "Pen", modifiers: 0, hid_key_codes: [0x13], hold_mode: false },
  { id: "eraser", label: "Eraser", modifiers: 0, hid_key_codes: [0x08], hold_mode: false },
];

function summarizeStylusAction(
  action: StylusButtonAction | undefined,
  appShortcuts: ShortcutKeySpec[],
  t: Messages
): string {
  if (!action || action.kind === "disabled") return t.actionDisabled;
  if (action.kind === "mouse_button") {
    return action.button === 1 ? t.mouseLeft : action.button === 4 ? t.mouseMiddle : t.mouseRight;
  }
  if (action.kind === "shortcut") {
    return formatShortcutCombo(action.modifiers, action.hid_key_codes);
  }
  if (action.kind === "general_shortcut") {
    const found = GENERAL_SHORTCUTS.find((s) => s.id === action.shortcut_id);
    if (!found) return t.actionDisabled;
    const name = t.generalShortcutLabels[found.id] ?? found.label;
    return `${name} (${formatShortcutCombo(found.modifiers, found.hid_key_codes)})`;
  }
  if (action.kind === "app_shortcut") {
    const found = appShortcuts.find((s) => s.id === action.shortcut_id);
    return found
      ? `${found.label} (${formatShortcutCombo(found.modifiers, found.hid_key_codes)})`
      : t.actionDisabled;
  }
  return t.actionDisabled;
}

const GLOBAL_STYLUS_SELECTION = "__global_stylus__";

interface Props {
  status: ServerStatusDto;
  t: Messages;
  onStatusUpdated: (next: ServerStatusDto) => void;
  showToast: (msg: string) => void;
}

function makeEmptyShortcut(): ShortcutKeySpec {
  return {
    id: `k_${Math.random().toString(36).slice(2, 10)}`,
    label: "New Key",
    modifiers: 0,
    hid_key_codes: [0x1d], // Z
    hold_mode: false,
  };
}

function makeNewProfile(processName = ""): AppShortcutProfile {
  const cleanProc = processName.trim().toLowerCase();
  const baseName = cleanProc ? cleanProc.replace(/\.exe$/i, "") : "New App";
  const displayName = baseName.charAt(0).toUpperCase() + baseName.slice(1);
  return {
    id: `app_${Math.random().toString(36).slice(2, 10)}`,
    name: displayName,
    process_names: cleanProc ? [cleanProc] : [],
    title_contains: null,
    enabled: true,
    is_template: false,
    shortcuts: [],
    stylus_buttons: {},
  };
}

function defaultActionForKind(
  kind: StylusButtonAction["kind"],
  appShortcuts: ShortcutKeySpec[]
): StylusButtonAction {
  switch (kind) {
    case "general_shortcut":
      return { kind: "general_shortcut", shortcut_id: "undo" };
    case "app_shortcut":
      return { kind: "app_shortcut", shortcut_id: appShortcuts[0]?.id ?? "" };
    case "shortcut":
      return { kind: "shortcut", modifiers: HID_MOD_CTRL, hid_key_codes: [0x1d], hold_mode: false };
    case "mouse_button":
      return { kind: "mouse_button", button: 2 };
    case "disabled":
      return { kind: "disabled" };
  }
}

interface StylusEditorProps {
  title: string;
  subtitle: string;
  bindings: Record<string, StylusButtonAction>;
  globalBindings?: Record<string, StylusButtonAction>;
  allowInherit: boolean;
  appShortcuts?: ShortcutKeySpec[];
  recordingSlot: string | null;
  onStartRecordSlot: (slot: string | null) => void;
  onChangeSlot: (slot: StylusButtonSlot, action: StylusButtonAction | null) => void;
  t: Messages;
}

function StylusButtonsEditor({
  title,
  subtitle,
  bindings,
  globalBindings = {},
  allowInherit,
  appShortcuts = [],
  recordingSlot,
  onStartRecordSlot,
  onChangeSlot,
  t,
}: StylusEditorProps) {
  const groups: { key: string; heading: string; slots: StylusButtonSlot[]; accent: string }[] = [
    {
      key: "gestures",
      heading: t.stylusGroupGestures,
      slots: GESTURE_STYLUS_SLOTS,
      accent: "text-cyan-400",
    },
    {
      key: "physical",
      heading: t.stylusGroupPhysical,
      slots: PHYSICAL_STYLUS_SLOTS,
      accent: "text-indigo-400",
    },
  ];

  const renderSlotCard = (slot: StylusButtonSlot, iconAccent: string) => {
    const action = bindings[slot];
    const validKinds = allowInherit
      ? ["app_shortcut", "general_shortcut", "shortcut", "mouse_button", "disabled"]
      : ["general_shortcut", "shortcut", "mouse_button", "disabled"];
    const selectVal =
      action && validKinds.includes(action.kind)
        ? action.kind
        : allowInherit
          ? "inherit"
          : "disabled";
    const isRecording = recordingSlot === slot;
    const isDisabled = selectVal === "disabled";
    const isInherited = selectVal === "inherit";
    const isConfigured = !isDisabled && !isInherited;
    const SlotIcon = slotIcon(slot);
    const meta = t.stylusSlots[slot] ?? { title: slot, hint: "" };

    const statusBadge = isInherited
      ? `${t.actionInheritGlobal} → ${summarizeStylusAction(globalBindings[slot], [], t)}`
      : summarizeStylusAction(action, appShortcuts, t);

    return (
      <div
        key={slot}
        className={`rounded-xl border border-l-4 p-3 transition ${
          isConfigured
            ? "border-slate-700/90 border-l-indigo-400 bg-slate-950/90"
            : isInherited
              ? "border-slate-800/90 border-l-slate-600 bg-slate-950/60"
              : "border-slate-800/60 border-l-slate-800 bg-slate-950/35 opacity-65 hover:opacity-95"
        }`}
      >
        <div className="flex flex-wrap items-center justify-between gap-2">
          <div className="flex min-w-0 items-center gap-2.5">
            <div
              className={`flex h-8 w-8 shrink-0 items-center justify-center rounded-lg ${
                isConfigured ? "bg-indigo-500/15" : "bg-slate-900"
              }`}
            >
              <SlotIcon className={`h-4 w-4 ${isConfigured ? iconAccent : "text-slate-500"}`} />
            </div>
            <div className="min-w-0">
              <div className="flex flex-wrap items-center gap-2">
                <span className="text-xs font-semibold text-slate-100">{meta.title}</span>
                <span
                  className={`rounded-md px-1.5 py-0.5 font-mono text-[10px] ${
                    isConfigured
                      ? "bg-indigo-500/20 text-indigo-200"
                      : "bg-slate-800/80 text-slate-400"
                  }`}
                >
                  {statusBadge}
                </span>
              </div>
              {meta.hint && (
                <div className="mt-0.5 text-[11px] text-slate-500">{meta.hint}</div>
              )}
            </div>
          </div>

          <select
            value={selectVal}
            onChange={(e) => {
              const v = e.target.value;
              if (v === "inherit") {
                onChangeSlot(slot, null);
              } else {
                onChangeSlot(
                  slot,
                  defaultActionForKind(v as StylusButtonAction["kind"], appShortcuts)
                );
              }
              if (isRecording) onStartRecordSlot(null);
            }}
            className="rounded-lg border border-slate-700 bg-slate-900 px-2.5 py-1.5 text-xs text-slate-100 focus:border-indigo-400 focus:outline-none"
          >
            {allowInherit && <option value="inherit">{t.actionInheritGlobal}</option>}
            {allowInherit && <option value="app_shortcut">{t.actionAppShortcut}</option>}
            <option value="general_shortcut">{t.actionGeneralShortcut}</option>
            <option value="shortcut">{t.actionShortcut}</option>
            <option value="mouse_button">{t.actionMouse}</option>
            <option value="disabled">{t.actionDisabled}</option>
          </select>
        </div>

        {action?.kind === "general_shortcut" && (
          <div className="mt-2.5 flex items-center gap-2 border-t border-slate-800/80 pt-2.5">
            <select
              value={
                GENERAL_SHORTCUTS.some((s) => s.id === action.shortcut_id)
                  ? action.shortcut_id
                  : GENERAL_SHORTCUTS[0].id
              }
              onChange={(e) =>
                onChangeSlot(slot, {
                  kind: "general_shortcut",
                  shortcut_id: e.target.value,
                })
              }
              className="rounded-lg border border-slate-700 bg-slate-900 px-2.5 py-1 text-xs text-slate-200 focus:border-indigo-400 focus:outline-none"
            >
              {GENERAL_SHORTCUTS.map((s) => (
                <option key={s.id} value={s.id}>
                  {t.generalShortcutLabels[s.id] ?? s.label} (
                  {formatShortcutCombo(s.modifiers, s.hid_key_codes)})
                </option>
              ))}
            </select>
          </div>
        )}

        {allowInherit && action?.kind === "app_shortcut" && (
          <div className="mt-2.5 flex items-center gap-2 border-t border-slate-800/80 pt-2.5">
            {appShortcuts.length > 0 ? (
              <select
                value={
                  appShortcuts.some((s) => s.id === action.shortcut_id)
                    ? action.shortcut_id
                    : appShortcuts[0].id
                }
                onChange={(e) =>
                  onChangeSlot(slot, {
                    kind: "app_shortcut",
                    shortcut_id: e.target.value,
                  })
                }
                className="rounded-lg border border-slate-700 bg-slate-900 px-2.5 py-1 text-xs text-slate-200 focus:border-indigo-400 focus:outline-none"
              >
                {appShortcuts.map((s) => (
                  <option key={s.id} value={s.id}>
                    {s.label} ({formatShortcutCombo(s.modifiers, s.hid_key_codes)})
                  </option>
                ))}
              </select>
            ) : (
              <span className="text-[11px] text-amber-300/80">
                {t.noAppShortcutsAvailable}
              </span>
            )}
          </div>
        )}

        {action?.kind === "shortcut" && (
          <div className="mt-2.5 flex flex-wrap items-center gap-2 border-t border-slate-800/80 pt-2.5">
            <div className="flex items-center gap-1">
              {[
                { mask: HID_MOD_CTRL, name: "Ctrl" },
                { mask: HID_MOD_SHIFT, name: "Shift" },
                { mask: HID_MOD_ALT, name: "Alt" },
                { mask: HID_MOD_WIN, name: "Win" },
              ].map((m) => {
                const on = (action.modifiers & m.mask) !== 0;
                return (
                  <button
                    key={m.name}
                    type="button"
                    onClick={() =>
                      onChangeSlot(slot, {
                        ...action,
                        modifiers: on
                          ? action.modifiers & ~m.mask
                          : action.modifiers | m.mask,
                      })
                    }
                    className={`rounded-md px-1.5 py-1 text-[10px] font-semibold transition ${
                      on
                        ? "bg-indigo-500/30 text-indigo-200 ring-1 ring-indigo-400/50"
                        : "bg-slate-900 text-slate-500 hover:text-slate-300"
                    }`}
                  >
                    {m.name}
                  </button>
                );
              })}
            </div>

            <select
              value={action.hid_key_codes[0] ?? 0}
              onChange={(e) => {
                const val = Number(e.target.value);
                onChangeSlot(slot, {
                  ...action,
                  hid_key_codes: val > 0 ? [val] : [],
                });
              }}
              className="rounded-lg border border-slate-700 bg-slate-900 px-2 py-1 font-mono text-xs text-slate-200 focus:border-indigo-400 focus:outline-none"
            >
              <option value={0}>{t.noMainKey}</option>
              {HID_KEY_OPTIONS.map((k) => (
                <option key={k.usage} value={k.usage}>
                  {k.label}
                </option>
              ))}
            </select>

            <button
              type="button"
              onClick={() => onStartRecordSlot(isRecording ? null : slot)}
              className={`rounded-lg px-2 py-1 text-[11px] font-medium transition ${
                isRecording
                  ? "bg-amber-500/25 text-amber-200 ring-1 ring-amber-400"
                  : "bg-slate-800 text-slate-300 hover:bg-slate-700"
              }`}
            >
              {isRecording ? t.pressKeyNow : t.recordKey}
            </button>

            <label className="ml-auto flex cursor-pointer items-center gap-1 text-[11px] text-slate-300">
              <input
                type="checkbox"
                checked={action.hold_mode}
                onChange={(e) =>
                  onChangeSlot(slot, { ...action, hold_mode: e.target.checked })
                }
                className="h-3.5 w-3.5 accent-indigo-500"
              />
              {t.holdModeLabel}
            </label>
          </div>
        )}

        {action?.kind === "mouse_button" && (
          <div className="mt-2.5 flex items-center gap-2 border-t border-slate-800/80 pt-2.5">
            <select
              value={action.button}
              onChange={(e) =>
                onChangeSlot(slot, {
                  kind: "mouse_button",
                  button: Number(e.target.value),
                })
              }
              className="rounded-lg border border-slate-700 bg-slate-900 px-2.5 py-1 text-xs text-slate-200 focus:border-indigo-400 focus:outline-none"
            >
              <option value={1}>{t.mouseLeft}</option>
              <option value={2}>{t.mouseRight}</option>
              <option value={4}>{t.mouseMiddle}</option>
            </select>
          </div>
        )}
      </div>
    );
  };

  return (
    <div className="space-y-4">
      <div>
        <h4 className="flex items-center gap-1.5 text-xs font-semibold uppercase tracking-wide text-slate-300">
          <PenTool className="h-3.5 w-3.5 text-indigo-400" />
          {title}
        </h4>
        <p className="mt-0.5 text-[11px] text-slate-400">{subtitle}</p>
      </div>

      {groups.map((grp) => (
        <div key={grp.key} className="space-y-2">
          <div className="flex items-center gap-2 pt-1">
            <span className="text-[11px] font-semibold text-slate-400">{grp.heading}</span>
            <div className="h-px flex-1 bg-slate-800/80" />
          </div>
          {grp.slots.map((slot) => renderSlotCard(slot, grp.accent))}
        </div>
      ))}
    </div>
  );
}

export function AppProfilesTab({ status, t, onStatusUpdated, showToast }: Props) {
  const [selectedId, setSelectedId] = useState<string | null>(GLOBAL_STYLUS_SELECTION);
  const [draft, setDraft] = useState<AppShortcutProfile | null>(null);
  const [processInput, setProcessInput] = useState<string>("");
  const [globalStylusDraft, setGlobalStylusDraft] = useState<Record<string, StylusButtonAction>>(
    () => structuredClone(status.global_stylus_buttons ?? {})
  );
  const [recordingIdx, setRecordingIdx] = useState<number | null>(null);
  const [recordingStylusSlot, setRecordingStylusSlot] = useState<string | null>(null);

  const selectGlobalStylus = () => {
    setSelectedId(GLOBAL_STYLUS_SELECTION);
    setDraft(null);
    setGlobalStylusDraft(structuredClone(status.global_stylus_buttons ?? {}));
    setRecordingIdx(null);
    setRecordingStylusSlot(null);
  };

  const selectProfile = (p: AppShortcutProfile) => {
    setSelectedId(p.id);
    setDraft(structuredClone({ ...p, stylus_buttons: p.stylus_buttons ?? {} }));
    setProcessInput(p.process_names.join(", "));
    setRecordingIdx(null);
    setRecordingStylusSlot(null);
  };

  // Capture physical keyboard combo for either shortcut row OR stylus button slot
  useEffect(() => {
    if (recordingIdx === null && recordingStylusSlot === null) return;
    const onKeyDown = (e: KeyboardEvent) => {
      e.preventDefault();
      e.stopPropagation();
      const usage = domCodeToHidUsage(e.code);
      if (usage === null) return;

      let mods = 0;
      if (e.ctrlKey) mods |= HID_MOD_CTRL;
      if (e.shiftKey) mods |= HID_MOD_SHIFT;
      if (e.altKey) mods |= HID_MOD_ALT;
      if (e.metaKey) mods |= HID_MOD_WIN;

      if (recordingIdx !== null) {
        setDraft((prev) => {
          if (!prev) return prev;
          const shortcuts = [...prev.shortcuts];
          if (!shortcuts[recordingIdx]) return prev;
          shortcuts[recordingIdx] = {
            ...shortcuts[recordingIdx],
            modifiers: mods,
            hid_key_codes: [usage],
          };
          return { ...prev, shortcuts };
        });
        setRecordingIdx(null);
      } else if (recordingStylusSlot !== null) {
        if (selectedId === GLOBAL_STYLUS_SELECTION) {
          setGlobalStylusDraft((prev) => {
            const cur = prev[recordingStylusSlot];
            const hold = cur?.kind === "shortcut" ? cur.hold_mode : false;
            return {
              ...prev,
              [recordingStylusSlot]: {
                kind: "shortcut",
                modifiers: mods,
                hid_key_codes: [usage],
                hold_mode: hold,
              },
            };
          });
        } else {
          setDraft((prev) => {
            if (!prev) return prev;
            const cur = prev.stylus_buttons[recordingStylusSlot];
            const hold = cur?.kind === "shortcut" ? cur.hold_mode : false;
            return {
              ...prev,
              stylus_buttons: {
                ...prev.stylus_buttons,
                [recordingStylusSlot]: {
                  kind: "shortcut",
                  modifiers: mods,
                  hid_key_codes: [usage],
                  hold_mode: hold,
                },
              },
            };
          });
        }
        setRecordingStylusSlot(null);
      }
    };
    window.addEventListener("keydown", onKeyDown, true);
    return () => window.removeEventListener("keydown", onKeyDown, true);
  }, [recordingIdx, recordingStylusSlot, selectedId]);

  const handleToggleEnabled = async (profile: AppShortcutProfile) => {
    try {
      const updated = { ...profile, enabled: !profile.enabled };
      const next = await invoke<ServerStatusDto>("upsert_app_profile", { profile: updated });
      onStatusUpdated(next);
      if (draft?.id === profile.id) {
        setDraft((d) => (d ? { ...d, enabled: updated.enabled } : d));
      }
    } catch (err) {
      showToast(String(err));
    }
  };

  const handleSaveGlobalStylus = async () => {
    try {
      const next = await invoke<ServerStatusDto>("set_global_stylus_buttons", {
        buttons: globalStylusDraft,
      });
      onStatusUpdated(next);
      setGlobalStylusDraft(structuredClone(next.global_stylus_buttons ?? {}));
      showToast(t.toastStylusSaved);
    } catch (err) {
      showToast(String(err));
    }
  };

  const handleSave = async () => {
    if (!draft) return;
    const parsedProcs = processInput
      .split(",")
      .map((s) => s.trim().toLowerCase())
      .filter(Boolean);
    const payload: AppShortcutProfile = {
      ...draft,
      process_names: parsedProcs,
      title_contains: draft.title_contains?.trim() || null,
    };
    try {
      const next = await invoke<ServerStatusDto>("upsert_app_profile", { profile: payload });
      onStatusUpdated(next);
      const saved = next.app_profiles.find((p) => p.id === payload.id) ?? payload;
      selectProfile(saved);
      showToast(t.toastProfileSaved(saved.name));
    } catch (err) {
      showToast(String(err));
    }
  };

  const handleDelete = async (id: string) => {
    try {
      const next = await invoke<ServerStatusDto>("delete_app_profile", { id });
      onStatusUpdated(next);
      showToast(t.toastProfileDeleted);
      if (next.app_profiles.length > 0) {
        selectProfile(next.app_profiles[0]);
      } else {
        selectGlobalStylus();
      }
    } catch (err) {
      showToast(String(err));
    }
  };

  const handleResetTemplates = async () => {
    try {
      const next = await invoke<ServerStatusDto>("reset_default_profiles");
      onStatusUpdated(next);
      if (selectedId !== GLOBAL_STYLUS_SELECTION && next.app_profiles.length > 0) {
        const match = next.app_profiles.find((p) => p.id === selectedId) ?? next.app_profiles[0];
        selectProfile(match);
      }
      showToast(t.toastTemplatesReset);
    } catch (err) {
      showToast(String(err));
    }
  };

  const handleCreateForProcess = (processName: string) => {
    const existing = status.app_profiles.find((p) =>
      p.process_names.some((n) => n.toLowerCase() === processName.toLowerCase())
    );
    if (existing) {
      selectProfile(existing);
      return;
    }
    const created = makeNewProfile(processName);
    setSelectedId(created.id);
    setDraft(created);
    setProcessInput(created.process_names.join(", "));
    setRecordingIdx(null);
    setRecordingStylusSlot(null);
  };

  const updateShortcut = (idx: number, patch: Partial<ShortcutKeySpec>) => {
    setDraft((prev) => {
      if (!prev) return prev;
      const shortcuts = [...prev.shortcuts];
      shortcuts[idx] = { ...shortcuts[idx], ...patch };
      return { ...prev, shortcuts };
    });
  };

  const moveShortcut = (idx: number, dir: -1 | 1) => {
    setDraft((prev) => {
      if (!prev) return prev;
      const target = idx + dir;
      if (target < 0 || target >= prev.shortcuts.length) return prev;
      const shortcuts = [...prev.shortcuts];
      [shortcuts[idx], shortcuts[target]] = [shortcuts[target], shortcuts[idx]];
      return { ...prev, shortcuts };
    });
  };

  const removeShortcut = (idx: number) => {
    setDraft((prev) => {
      if (!prev) return prev;
      return { ...prev, shortcuts: prev.shortcuts.filter((_, i) => i !== idx) };
    });
    if (recordingIdx === idx) setRecordingIdx(null);
  };

  const fg = status.foreground_app;

  return (
    <div className="space-y-5">
      {/* Live Foreground Window Monitor */}
      <section className="rounded-2xl border border-slate-800 bg-slate-900/60 p-5">
        <div className="mb-3 flex flex-wrap items-center justify-between gap-3">
          <div className="flex items-center gap-2.5">
            <AppWindow className="h-5 w-5 text-indigo-400" />
            <div>
              <h2 className="text-base font-semibold">{t.foregroundWindowTitle}</h2>
              <p className="text-xs text-slate-400">{t.profilesDesc}</p>
            </div>
          </div>
          {fg && (
            <button
              onClick={() => handleCreateForProcess(fg.process_name)}
              className="inline-flex items-center gap-1.5 rounded-xl bg-indigo-500/20 px-3 py-1.5 text-xs font-semibold text-indigo-200 ring-1 ring-indigo-500/40 hover:bg-indigo-500/30"
            >
              <Plus className="h-3.5 w-3.5" />
              {t.addForApp}
            </button>
          )}
        </div>

        <div className="grid grid-cols-1 gap-3 md:grid-cols-3">
          <div className="rounded-xl border border-slate-800 bg-slate-950/70 p-3.5 md:col-span-2">
            <div className="flex items-center gap-2">
              <span className="h-2 w-2 rounded-full bg-emerald-400" />
              <span className="font-mono text-sm font-semibold text-slate-100">
                {fg ? fg.process_name : t.noActiveApp}
              </span>
              {fg && (
                <span className="rounded-md bg-slate-800 px-1.5 py-0.5 font-mono text-[10px] text-slate-400">
                  PID {fg.pid}
                </span>
              )}
            </div>
            <div className="mt-1 truncate text-xs text-slate-400">
              {fg?.window_title || "—"}
            </div>
          </div>

          <div className="rounded-xl border border-slate-800 bg-slate-950/70 p-3.5">
            <div className="text-[11px] text-slate-400">{t.matchedProfile}</div>
            <div className="mt-1 flex items-center gap-2">
              <span
                className={`text-sm font-semibold ${
                  status.active_profile_name ? "text-emerald-300" : "text-slate-300"
                }`}
              >
                {status.active_profile_name ?? t.defaultProfileLabel}
              </span>
            </div>
          </div>
        </div>

        {/* Recently Detected Apps */}
        <div className="mt-4">
          <div className="mb-2 text-[11px] font-medium text-slate-400">{t.recentAppsLabel}</div>
          {status.recent_apps.length > 0 ? (
            <div className="flex flex-wrap gap-2">
              {status.recent_apps.map((app) => {
                const hasProfile = status.app_profiles.some((p) =>
                  p.process_names.some((n) => n.toLowerCase() === app.process_name.toLowerCase())
                );
                return (
                  <button
                    key={app.process_name}
                    onClick={() => handleCreateForProcess(app.process_name)}
                    title={app.window_title || app.executable_path}
                    className={`inline-flex items-center gap-1.5 rounded-lg border px-2.5 py-1 font-mono text-[11px] transition ${
                      hasProfile
                        ? "border-emerald-500/40 bg-emerald-500/10 text-emerald-200 hover:bg-emerald-500/20"
                        : "border-slate-800 bg-slate-950/70 text-slate-300 hover:border-indigo-500/40 hover:text-indigo-200"
                    }`}
                  >
                    <span>{app.process_name}</span>
                    {!hasProfile && <Plus className="h-3 w-3 opacity-70" />}
                  </button>
                );
              })}
            </div>
          ) : (
            <p className="text-xs text-slate-500">{t.noRecentApps}</p>
          )}
        </div>
      </section>

      {/* Profiles List + Editor */}
      <div className="grid grid-cols-1 gap-5 lg:grid-cols-12">
        {/* Left: Global Stylus Card + App Profiles List */}
        <section className="rounded-2xl border border-slate-800 bg-slate-900/60 p-4 lg:col-span-4 xl:col-span-3">
          <div className="mb-3 flex items-center justify-between gap-2">
            <h3 className="flex items-center gap-2 text-sm font-semibold">
              <Keyboard className="h-4 w-4 text-indigo-400" />
              {t.profilesTitle}
            </h3>
            <div className="flex items-center gap-1.5">
              <button
                onClick={() => {
                  const created = makeNewProfile();
                  setSelectedId(created.id);
                  setDraft(created);
                  setProcessInput("");
                  setRecordingIdx(null);
                  setRecordingStylusSlot(null);
                }}
                className="inline-flex items-center gap-1 rounded-lg bg-indigo-500 px-2.5 py-1.5 text-[11px] font-semibold text-white hover:bg-indigo-400"
              >
                <Plus className="h-3.5 w-3.5" />
                {t.newProfile}
              </button>
              <button
                onClick={handleResetTemplates}
                title={t.resetTemplates}
                className="rounded-lg bg-slate-800 p-1.5 text-slate-300 hover:bg-slate-700"
              >
                <RotateCcw className="h-3.5 w-3.5" />
              </button>
            </div>
          </div>

          <div className="space-y-2">
            {/* Pinned Global Stylus Buttons entry */}
            <div
              onClick={selectGlobalStylus}
              className={`cursor-pointer rounded-xl border p-3 transition ${
                selectedId === GLOBAL_STYLUS_SELECTION
                  ? "border-cyan-400 bg-cyan-500/15"
                  : "border-slate-800 bg-slate-950/70 hover:border-slate-700"
              }`}
            >
              <div className="flex items-center gap-2">
                <PenTool className="h-4 w-4 text-cyan-400" />
                <span className="text-sm font-semibold text-slate-100">{t.globalStylusTitle}</span>
              </div>
              <div className="mt-1 text-[11px] text-slate-400">
                {STYLUS_SLOTS.length} slots · Global Default
              </div>
            </div>

            {status.app_profiles.map((p) => {
              const selected = draft?.id === p.id;
              const active = status.active_profile_id === p.id;
              const stylusOverrides = Object.keys(p.stylus_buttons ?? {}).length;
              return (
                <div
                  key={p.id}
                  onClick={() => selectProfile(p)}
                  className={`cursor-pointer rounded-xl border p-3 transition ${
                    selected
                      ? "border-indigo-400 bg-indigo-500/15"
                      : "border-slate-800 bg-slate-950/60 hover:border-slate-700"
                  }`}
                >
                  <div className="flex items-center justify-between gap-2">
                    <div className="min-w-0">
                      <div className="flex items-center gap-1.5">
                        <span className="truncate text-sm font-semibold">{p.name}</span>
                        {active && (
                          <span className="rounded-full bg-emerald-500/20 px-1.5 py-0.5 text-[9px] font-bold text-emerald-300">
                            {t.activeBadge}
                          </span>
                        )}
                      </div>
                      <div className="mt-0.5 truncate font-mono text-[11px] text-slate-400">
                        {p.process_names.join(", ") || "—"}
                      </div>
                    </div>
                    <input
                      type="checkbox"
                      checked={p.enabled}
                      onClick={(e) => e.stopPropagation()}
                      onChange={() => handleToggleEnabled(p)}
                      className="h-4 w-4 accent-indigo-500"
                    />
                  </div>
                  <div className="mt-2 flex items-center gap-2 text-[10px] text-slate-500">
                    <span className="rounded bg-slate-800/80 px-1.5 py-0.5 text-slate-300">
                      {p.is_template ? t.templateBadge : t.customBadge}
                    </span>
                    <span>{p.shortcuts.length} keys</span>
                    {stylusOverrides > 0 && (
                      <span className="rounded bg-cyan-500/15 px-1.5 py-0.5 text-cyan-300">
                        {stylusOverrides} pen
                      </span>
                    )}
                  </div>
                </div>
              );
            })}
          </div>
        </section>

        {/* Right: Global Stylus Editor OR Selected App Profile Editor */}
        <section className="rounded-2xl border border-slate-800 bg-slate-900/60 p-5 lg:col-span-8 xl:col-span-9">
          {selectedId === GLOBAL_STYLUS_SELECTION ? (
            <div className="space-y-4">
              <StylusButtonsEditor
                title={t.globalStylusTitle}
                subtitle={t.globalStylusSubtitle}
                bindings={globalStylusDraft}
                allowInherit={false}
                recordingSlot={recordingStylusSlot}
                onStartRecordSlot={(slot) => {
                  setRecordingIdx(null);
                  setRecordingStylusSlot(slot);
                }}
                onChangeSlot={(slot, action) => {
                  if (!action) return;
                  setGlobalStylusDraft((prev) => ({ ...prev, [slot]: action }));
                }}
                t={t}
              />
              <div className="flex justify-end border-t border-slate-800 pt-4">
                <button
                  type="button"
                  onClick={handleSaveGlobalStylus}
                  className="inline-flex items-center gap-1.5 rounded-xl bg-indigo-500 px-4 py-2 text-xs font-semibold text-white hover:bg-indigo-400"
                >
                  <Save className="h-3.5 w-3.5" />
                  {t.saveGlobalStylus}
                </button>
              </div>
            </div>
          ) : draft ? (
            <div className="space-y-5">
              <div className="grid grid-cols-1 gap-3 md:grid-cols-2">
                <div>
                  <label className="mb-1 block text-xs font-medium text-slate-300">
                    {t.profileNameLabel}
                  </label>
                  <input
                    type="text"
                    value={draft.name}
                    onChange={(e) => setDraft({ ...draft, name: e.target.value })}
                    className="w-full rounded-xl border border-slate-700 bg-slate-950 px-3 py-2 text-sm text-slate-100 focus:border-indigo-400 focus:outline-none"
                  />
                </div>
                <div>
                  <label className="mb-1 block text-xs font-medium text-slate-300">
                    {t.processNamesLabel}
                  </label>
                  <input
                    type="text"
                    value={processInput}
                    placeholder={t.processNamesHint}
                    onChange={(e) => setProcessInput(e.target.value)}
                    className="w-full rounded-xl border border-slate-700 bg-slate-950 px-3 py-2 font-mono text-xs text-slate-100 focus:border-indigo-400 focus:outline-none"
                  />
                </div>
              </div>

              <div className="grid grid-cols-1 gap-3 md:grid-cols-3">
                <div className="md:col-span-2">
                  <label className="mb-1 block text-xs font-medium text-slate-300">
                    {t.titleContainsLabel}
                  </label>
                  <input
                    type="text"
                    value={draft.title_contains ?? ""}
                    placeholder={t.titleContainsPlaceholder}
                    onChange={(e) =>
                      setDraft({ ...draft, title_contains: e.target.value || null })
                    }
                    className="w-full rounded-xl border border-slate-700 bg-slate-950 px-3 py-2 text-xs text-slate-100 focus:border-indigo-400 focus:outline-none"
                  />
                </div>
                <div className="flex items-end">
                  <label className="flex w-full cursor-pointer items-center justify-between rounded-xl border border-slate-800 bg-slate-950/70 px-3 py-2 text-xs text-slate-200">
                    <span>{t.enabledLabel}</span>
                    <input
                      type="checkbox"
                      checked={draft.enabled}
                      onChange={(e) => setDraft({ ...draft, enabled: e.target.checked })}
                      className="h-4 w-4 accent-indigo-500"
                    />
                  </label>
                </div>
              </div>

              {/* Shortcuts list */}
              <div className="border-t border-slate-800 pt-4">
                <div className="mb-3 flex items-center justify-between">
                  <h4 className="text-xs font-semibold uppercase tracking-wide text-slate-300">
                    {t.shortcutsListTitle} ({draft.shortcuts.length})
                  </h4>
                  <button
                    onClick={() =>
                      setDraft({
                        ...draft,
                        shortcuts: [...draft.shortcuts, makeEmptyShortcut()],
                      })
                    }
                    className="inline-flex items-center gap-1 rounded-lg bg-slate-800 px-2.5 py-1.5 text-xs font-medium text-slate-200 hover:bg-slate-700"
                  >
                    <Plus className="h-3.5 w-3.5" />
                    {t.addShortcut}
                  </button>
                </div>

                <div className="max-h-72 space-y-2 overflow-y-auto pr-1">
                  {draft.shortcuts.map((sc, idx) => {
                    const isRecording = recordingIdx === idx;
                    const primaryKey = sc.hid_key_codes[0] ?? 0;
                    return (
                      <div
                        key={sc.id + idx}
                        className="flex flex-wrap items-center gap-2 rounded-xl border border-slate-800 bg-slate-950/70 p-2.5"
                      >
                        <input
                          type="text"
                          value={sc.label}
                          placeholder={t.shortcutLabelPlaceholder}
                          onChange={(e) => updateShortcut(idx, { label: e.target.value })}
                          className="w-24 rounded-lg border border-slate-700 bg-slate-900 px-2 py-1 text-xs text-slate-100 focus:border-indigo-400 focus:outline-none"
                        />

                        <div className="flex items-center gap-1">
                          {[
                            { mask: HID_MOD_CTRL, name: "Ctrl" },
                            { mask: HID_MOD_SHIFT, name: "Shift" },
                            { mask: HID_MOD_ALT, name: "Alt" },
                            { mask: HID_MOD_WIN, name: "Win" },
                          ].map((m) => {
                            const on = (sc.modifiers & m.mask) !== 0;
                            return (
                              <button
                                key={m.name}
                                type="button"
                                onClick={() =>
                                  updateShortcut(idx, {
                                    modifiers: on
                                      ? sc.modifiers & ~m.mask
                                      : sc.modifiers | m.mask,
                                  })
                                }
                                className={`rounded-md px-1.5 py-1 text-[10px] font-semibold transition ${
                                  on
                                    ? "bg-indigo-500/30 text-indigo-200 ring-1 ring-indigo-400/50"
                                    : "bg-slate-900 text-slate-500 hover:text-slate-300"
                                }`}
                              >
                                {m.name}
                              </button>
                            );
                          })}
                        </div>

                        <select
                          value={primaryKey}
                          onChange={(e) => {
                            const val = Number(e.target.value);
                            updateShortcut(idx, {
                              hid_key_codes: val > 0 ? [val] : [],
                            });
                          }}
                          className="rounded-lg border border-slate-700 bg-slate-900 px-2 py-1 font-mono text-xs text-slate-200 focus:border-indigo-400 focus:outline-none"
                        >
                          <option value={0}>{t.noMainKey}</option>
                          {HID_KEY_OPTIONS.map((k) => (
                            <option key={k.usage} value={k.usage}>
                              {k.label}
                            </option>
                          ))}
                        </select>

                        <button
                          type="button"
                          onClick={() => {
                            setRecordingStylusSlot(null);
                            setRecordingIdx(isRecording ? null : idx);
                          }}
                          className={`rounded-lg px-2 py-1 text-[11px] font-medium transition ${
                            isRecording
                              ? "bg-amber-500/25 text-amber-200 ring-1 ring-amber-400"
                              : "bg-slate-800 text-slate-300 hover:bg-slate-700"
                          }`}
                        >
                          {isRecording ? t.pressKeyNow : t.recordKey}
                        </button>

                        <label className="ml-auto flex cursor-pointer items-center gap-1 text-[11px] text-slate-300">
                          <input
                            type="checkbox"
                            checked={sc.hold_mode}
                            onChange={(e) => updateShortcut(idx, { hold_mode: e.target.checked })}
                            className="h-3.5 w-3.5 accent-indigo-500"
                          />
                          {t.holdModeLabel}
                        </label>

                        <span className="hidden rounded bg-slate-900 px-2 py-0.5 font-mono text-[10px] text-indigo-300 xl:inline">
                          {formatShortcutCombo(sc.modifiers, sc.hid_key_codes)}
                        </span>

                        <div className="flex items-center gap-0.5">
                          <button
                            type="button"
                            onClick={() => moveShortcut(idx, -1)}
                            disabled={idx === 0}
                            className="rounded p-1 text-slate-400 hover:bg-slate-800 disabled:opacity-30"
                          >
                            <ArrowUp className="h-3.5 w-3.5" />
                          </button>
                          <button
                            type="button"
                            onClick={() => moveShortcut(idx, 1)}
                            disabled={idx === draft.shortcuts.length - 1}
                            className="rounded p-1 text-slate-400 hover:bg-slate-800 disabled:opacity-30"
                          >
                            <ArrowDown className="h-3.5 w-3.5" />
                          </button>
                          <button
                            type="button"
                            onClick={() => removeShortcut(idx)}
                            className="rounded p-1 text-slate-400 hover:bg-rose-500/20 hover:text-rose-300"
                          >
                            <Trash2 className="h-3.5 w-3.5" />
                          </button>
                        </div>
                      </div>
                    );
                  })}
                </div>
              </div>

              {/* Per-App Stylus Button Overrides */}
              <div className="border-t border-slate-800 pt-4">
                <StylusButtonsEditor
                  title={t.perAppStylusTitle}
                  subtitle={t.perAppStylusSubtitle}
                  bindings={draft.stylus_buttons}
                  globalBindings={status.global_stylus_buttons}
                  allowInherit={true}
                  appShortcuts={draft.shortcuts}
                  recordingSlot={recordingStylusSlot}
                  onStartRecordSlot={(slot) => {
                    setRecordingIdx(null);
                    setRecordingStylusSlot(slot);
                  }}
                  onChangeSlot={(slot, action) => {
                    setDraft((prev) => {
                      if (!prev) return prev;
                      const nextButtons = { ...prev.stylus_buttons };
                      if (action === null) {
                        delete nextButtons[slot];
                      } else {
                        nextButtons[slot] = action;
                      }
                      return { ...prev, stylus_buttons: nextButtons };
                    });
                  }}
                  t={t}
                />
              </div>

              {/* Footer Actions */}
              <div className="flex items-center justify-between border-t border-slate-800 pt-4">
                <button
                  type="button"
                  onClick={() => handleDelete(draft.id)}
                  className="inline-flex items-center gap-1.5 rounded-xl border border-rose-500/30 bg-rose-500/10 px-3.5 py-2 text-xs font-semibold text-rose-300 hover:bg-rose-500/20"
                >
                  <Trash2 className="h-3.5 w-3.5" />
                  {t.deleteProfile}
                </button>
                <button
                  type="button"
                  onClick={handleSave}
                  className="inline-flex items-center gap-1.5 rounded-xl bg-indigo-500 px-4 py-2 text-xs font-semibold text-white hover:bg-indigo-400"
                >
                  <Save className="h-3.5 w-3.5" />
                  {t.saveProfile}
                </button>
              </div>
            </div>
          ) : (
            <div className="flex h-64 items-center justify-center text-xs text-slate-500">
              {t.selectOrCreateProfile}
            </div>
          )}
        </section>
      </div>
    </div>
  );
}
