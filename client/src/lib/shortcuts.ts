// Catálogo completo de atalhos de teclado por plataforma (Windows, Linux, macOS).
// No desktop Windows, os atalhos também são capturados nativamente pelo gancho WH_KEYBOARD_LL
// quando a sessão está focada; este catálogo permite enviá-los com 1 clique (inclusive no console Web).
import type { Platform } from "./api";
import type { MsgKey } from "./i18n";

export interface ShortcutItem {
  id: string;
  label: MsgKey;
  /** Rótulos curtos exibidos como badges <kbd> no menu */
  keysDisplay: string[];
  /** Códigos físicos W3C (KeyboardEvent.code) enviados ao host remoto */
  codes: string[];
  /** Verdadeiro para Ctrl+Alt+Del (dispara SendSAS real no Windows remoto) */
  sas?: boolean;
  /** Destaque visual na lista */
  accent?: boolean;
}

export interface ShortcutGroup {
  id: string;
  title: MsgKey;
  items: ShortcutItem[];
}

export const WINDOWS_SHORTCUT_GROUPS: ShortcutGroup[] = [
  {
    id: "system",
    title: "shortcuts.catSystem",
    items: [
      {
        id: "ctrl-alt-del",
        label: "combo.ctrlAltDel",
        keysDisplay: ["Ctrl", "Alt", "Del"],
        codes: ["ControlLeft", "AltLeft", "Delete"],
        sas: true,
        accent: true,
      },
      {
        id: "task-manager",
        label: "combo.taskManager",
        keysDisplay: ["Ctrl", "Shift", "Esc"],
        codes: ["ControlLeft", "ShiftLeft", "Escape"],
      },
      {
        id: "win-l",
        label: "combo.winL",
        keysDisplay: ["Win", "L"],
        codes: ["MetaLeft", "KeyL"],
      },
      {
        id: "win-x",
        label: "combo.winX",
        keysDisplay: ["Win", "X"],
        codes: ["MetaLeft", "KeyX"],
      },
      {
        id: "win-i",
        label: "combo.winI",
        keysDisplay: ["Win", "I"],
        codes: ["MetaLeft", "KeyI"],
      },
      {
        id: "win-pause",
        label: "combo.winPause",
        keysDisplay: ["Win", "Pause"],
        codes: ["MetaLeft", "Pause"],
      },
    ],
  },
  {
    id: "windows",
    title: "shortcuts.catWindows",
    items: [
      {
        id: "win-start",
        label: "combo.winStart",
        keysDisplay: ["Win"],
        codes: ["MetaLeft"],
      },
      {
        id: "alt-tab",
        label: "combo.altTab",
        keysDisplay: ["Alt", "Tab"],
        codes: ["AltLeft", "Tab"],
      },
      {
        id: "win-tab",
        label: "combo.winTab",
        keysDisplay: ["Win", "Tab"],
        codes: ["MetaLeft", "Tab"],
      },
      {
        id: "win-d",
        label: "combo.winD",
        keysDisplay: ["Win", "D"],
        codes: ["MetaLeft", "KeyD"],
      },
      {
        id: "win-m",
        label: "combo.winM",
        keysDisplay: ["Win", "M"],
        codes: ["MetaLeft", "KeyM"],
      },
      {
        id: "alt-f4",
        label: "combo.altF4",
        keysDisplay: ["Alt", "F4"],
        codes: ["AltLeft", "F4"],
      },
      {
        id: "win-up",
        label: "combo.winUp",
        keysDisplay: ["Win", "↑"],
        codes: ["MetaLeft", "ArrowUp"],
      },
      {
        id: "win-left",
        label: "combo.winLeft",
        keysDisplay: ["Win", "←"],
        codes: ["MetaLeft", "ArrowLeft"],
      },
      {
        id: "win-right",
        label: "combo.winRight",
        keysDisplay: ["Win", "→"],
        codes: ["MetaLeft", "ArrowRight"],
      },
      {
        id: "win-ctrl-d",
        label: "combo.winCtrlD",
        keysDisplay: ["Win", "Ctrl", "D"],
        codes: ["MetaLeft", "ControlLeft", "KeyD"],
      },
      {
        id: "win-ctrl-left",
        label: "combo.winCtrlLeft",
        keysDisplay: ["Win", "Ctrl", "←"],
        codes: ["MetaLeft", "ControlLeft", "ArrowLeft"],
      },
      {
        id: "win-ctrl-right",
        label: "combo.winCtrlRight",
        keysDisplay: ["Win", "Ctrl", "→"],
        codes: ["MetaLeft", "ControlLeft", "ArrowRight"],
      },
    ],
  },
  {
    id: "tools",
    title: "shortcuts.catTools",
    items: [
      {
        id: "win-e",
        label: "combo.winE",
        keysDisplay: ["Win", "E"],
        codes: ["MetaLeft", "KeyE"],
      },
      {
        id: "win-r",
        label: "combo.winR",
        keysDisplay: ["Win", "R"],
        codes: ["MetaLeft", "KeyR"],
      },
      {
        id: "win-s",
        label: "combo.winS",
        keysDisplay: ["Win", "S"],
        codes: ["MetaLeft", "KeyS"],
      },
      {
        id: "win-v",
        label: "combo.winV",
        keysDisplay: ["Win", "V"],
        codes: ["MetaLeft", "KeyV"],
      },
      {
        id: "win-p",
        label: "combo.winP",
        keysDisplay: ["Win", "P"],
        codes: ["MetaLeft", "KeyP"],
      },
      {
        id: "win-shift-s",
        label: "combo.winShiftS",
        keysDisplay: ["Win", "Shift", "S"],
        codes: ["MetaLeft", "ShiftLeft", "KeyS"],
      },
      {
        id: "print-screen",
        label: "combo.printScreen",
        keysDisplay: ["PrtSc"],
        codes: ["PrintScreen"],
      },
      {
        id: "alt-print-screen",
        label: "combo.altPrintScreen",
        keysDisplay: ["Alt", "PrtSc"],
        codes: ["AltLeft", "PrintScreen"],
      },
      {
        id: "shift-f10",
        label: "combo.shiftF10",
        keysDisplay: ["Shift", "F10"],
        codes: ["ShiftLeft", "F10"],
      },
    ],
  },
  {
    id: "edit",
    title: "shortcuts.catEdit",
    items: [
      {
        id: "copy",
        label: "combo.copy",
        keysDisplay: ["Ctrl", "C"],
        codes: ["ControlLeft", "KeyC"],
      },
      {
        id: "paste",
        label: "combo.paste",
        keysDisplay: ["Ctrl", "V"],
        codes: ["ControlLeft", "KeyV"],
      },
      {
        id: "cut",
        label: "combo.cut",
        keysDisplay: ["Ctrl", "X"],
        codes: ["ControlLeft", "KeyX"],
      },
      {
        id: "undo",
        label: "combo.undo",
        keysDisplay: ["Ctrl", "Z"],
        codes: ["ControlLeft", "KeyZ"],
      },
      {
        id: "select-all",
        label: "combo.selectAll",
        keysDisplay: ["Ctrl", "A"],
        codes: ["ControlLeft", "KeyA"],
      },
      {
        id: "refresh",
        label: "combo.refresh",
        keysDisplay: ["F5"],
        codes: ["F5"],
      },
    ],
  },
];

export const LINUX_SHORTCUT_GROUPS: ShortcutGroup[] = [
  {
    id: "linux",
    title: "shortcuts.catSystem",
    items: [
      { id: "super", label: "combo.super", keysDisplay: ["Super"], codes: ["MetaLeft"] },
      { id: "alt-tab", label: "combo.altTab", keysDisplay: ["Alt", "Tab"], codes: ["AltLeft", "Tab"] },
      { id: "super-d", label: "combo.superD", keysDisplay: ["Super", "D"], codes: ["MetaLeft", "KeyD"] },
      { id: "terminal", label: "combo.terminal", keysDisplay: ["Ctrl", "Alt", "T"], codes: ["ControlLeft", "AltLeft", "KeyT"] },
      { id: "alt-f2", label: "combo.altF2", keysDisplay: ["Alt", "F2"], codes: ["AltLeft", "F2"] },
      { id: "super-l", label: "combo.superL", keysDisplay: ["Super", "L"], codes: ["MetaLeft", "KeyL"] },
      { id: "alt-f4", label: "combo.altF4", keysDisplay: ["Alt", "F4"], codes: ["AltLeft", "F4"] },
      { id: "print-screen", label: "combo.printScreen", keysDisplay: ["PrtSc"], codes: ["PrintScreen"] },
    ],
  },
];

export const MAC_SHORTCUT_GROUPS: ShortcutGroup[] = [
  {
    id: "mac",
    title: "shortcuts.catSystem",
    items: [
      { id: "cmd-tab", label: "combo.cmdTab", keysDisplay: ["⌘", "Tab"], codes: ["MetaLeft", "Tab"] },
      { id: "spotlight", label: "combo.spotlight", keysDisplay: ["⌘", "Space"], codes: ["MetaLeft", "Space"] },
      { id: "mission-control", label: "combo.missionControl", keysDisplay: ["⌃", "↑"], codes: ["ControlLeft", "ArrowUp"] },
      { id: "force-quit", label: "combo.forceQuit", keysDisplay: ["⌘", "⌥", "Esc"], codes: ["MetaLeft", "AltLeft", "Escape"] },
      { id: "cmd-q", label: "combo.cmdQ", keysDisplay: ["⌘", "Q"], codes: ["MetaLeft", "KeyQ"] },
      { id: "lock-mac", label: "combo.lockMac", keysDisplay: ["⌃", "⌘", "Q"], codes: ["ControlLeft", "MetaLeft", "KeyQ"] },
      { id: "screenshot-mac", label: "combo.screenshotMac", keysDisplay: ["⌘", "⇧", "5"], codes: ["MetaLeft", "ShiftLeft", "Digit5"] },
    ],
  },
];

/** Retorna os grupos de atalhos correspondentes ao sistema operacional remoto. */
export function shortcutGroupsFor(platform: Platform | null, os: string): ShortcutGroup[] {
  if (platform === "mac") return MAC_SHORTCUT_GROUPS;
  if (platform === "linux") return LINUX_SHORTCUT_GROUPS;
  if (platform === "windows") return WINDOWS_SHORTCUT_GROUPS;
  return os === "" || /windows/i.test(os)
    ? WINDOWS_SHORTCUT_GROUPS
    : /^macos/i.test(os)
      ? MAC_SHORTCUT_GROUPS
      : LINUX_SHORTCUT_GROUPS;
}
