// Interface language: only Portuguese (Brazil).
// Interface language: only Portuguese (Brazil).
// The current language is decided by the Rust end (selected and recorded in config.toml's language field,
// if not selected, it follows the system language; if not Portuguese, use English).
// The language can also be changed from the tray menu, but will always default to Portuguese.
// Open the console via window.__AIRHAND_LANG__ injection, subsequent switching via "lang-changed" event sync.
// Switching calls api.setLanguage, recorded by the Rust end in the config file (web console has no config file, not saved).

import assert from "node:assert/strict";
import { test } from "node:test";
import { getLang, langFromTag, setLang, t, type MsgKey } from "../src/lib/i18n.ts";

// Interface language: only Portuguese (Brazil).
// The current language is decided by the Rust end (selected and recorded in config.toml's language field,
// if not selected, it follows the system language; if not Portuguese, use English).

test("linguagem suporta apenas Português (Brasil)", () => {
  // Only pt is supported; every tag falls back to pt
  assert.equal(langFromTag("pt"), "pt");
  assert.equal(langFromTag("pt-BR"), "pt");
  assert.equal(langFromTag("en"), "pt"); // fallback to pt
  assert.equal(langFromTag("zh"), "pt"); // fallback to pt
  assert.equal(langFromTag(""), "pt"); // fallback to pt
});

test("tags de linguagem caem para 'pt'", () => {
  // All Portuguese-related tags should return "pt"
  assert.equal(langFromTag("pt-BR"), "pt");
  assert.equal(langFromTag("pt-PT"), "pt");
  assert.equal(langFromTag("pt_BR"), "pt");
});

test("tags de linguagem caem para 'pt'", () => {
  // Non-Portuguese tags fall back to Portuguese (the only supported language)
  assert.equal(langFromTag("en-US"), "pt");
  assert.equal(langFromTag("fr-FR"), "pt");
  assert.equal(langFromTag("ja"), "pt");
  assert.equal(langFromTag("zh"), "pt");
});