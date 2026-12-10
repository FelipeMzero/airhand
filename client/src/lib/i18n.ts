// Interface language: only Portuguese (Brazil).
//
// The current language is decided by the Rust end (selected and recorded in config.toml's language field,
// if not selected, it follows the system language; if not Portuguese, use Portuguese as fallback.
// The language can also be changed from the tray menu, but will always default to Portuguese.
// Open the console via window.__AIRHAND_LANG__ injection, subsequent switching via "lang-changed" event sync.
// Switching calls api.setLanguage, recorded by the Rust end in the config file (web console has no config file, not saved).
// Vocabulary is in src/locales/.
// NOTE: Only pt-BR is supported; other languages automatically fall back to pt.

import { useSyncExternalStore } from "react";
import pt from "../locales/pt.ts";

export type Lang = "pt";

export type Params = Record<string, string | number | boolean>;
/** 文案：字符串里的 {name} 会被参数替换；需要处理单复数等情况时写成函数 */
export type Msg = string | ((p: Params) => string);
/** Full vocabulary list (based on locales/pt.ts) */
export type MsgKey = string;

const DICT: Record<Lang, Record<MsgKey, Msg>> = { pt };

/** Rust i18n::Lang::from_tag rule adapted: only Portuguese is supported, others fall back to Portuguese */
export function langFromTag(tag: string | undefined | null): Lang {
  const s = tag?.trim() ?? "";
  if (/^pt(?:[-_.@]|$)/i.test(s)) return "pt";
  return "pt"; // Always default to Portuguese; the Rust end handles fallback
}

function initialLang(): Lang {
  const injected = (globalThis as { __AIRHAND_LANG__?: unknown }).__AIRHAND_LANG__;
  if (injected === "pt") return injected;
  // Sem injeção (ex: abrir o console diretamente no navegador): seguir a linguagem do sistema WebView
  return langFromTag(globalThis.navigator?.language);
}

let lang: Lang = initialLang();
const listeners = new Set<() => void>();

function applyDocument() {
  if (typeof document === "undefined") return;
  document.documentElement.lang = "pt-BR";
  document.title = t("app.title");
}
applyDocument();

export const getLang = () => lang;

/** Only switch interface (notify Rust end to use api.setLanguage) */
export function setLang(next: Lang) {
  if (next === lang) return;
  lang = next;
  applyDocument();
  for (const l of listeners) l();
}

function subscribe(fn: () => void) {
  listeners.add(fn);
  return () => void listeners.delete(fn);
}

export function t(key: MsgKey, params?: Params): string {
  // Missing entry (e.g., Rust end added a new problem type but frontend hasn't caught up) shows key instead of erroring
  const m = DICT[lang][key] ?? key;
  if (typeof m === "function") return m(params ?? {});
  if (!params) return m;
  return m.replace(/\{(\w+)\}/g, (all, k: string) => (k in params ? String(params[k]) : all));
}

/** Component usage: re-renders when language changes */
export function useT(): typeof t {
  useSyncExternalStore(subscribe, getLang);
  return t;
}

export function useLang(): Lang {
  return useSyncExternalStore(subscribe, getLang);
}
