import assert from "node:assert/strict";
import test from "node:test";
import en from "../src/locales/en.ts";
import pt from "../src/locales/pt.ts";
import zh from "../src/locales/zh.ts";
import {
  LINUX_SHORTCUT_GROUPS,
  MAC_SHORTCUT_GROUPS,
  shortcutGroupsFor,
  WINDOWS_SHORTCUT_GROUPS,
} from "../src/lib/shortcuts.ts";

test("catálogo de atalhos do Windows contém todos os atalhos essenciais e traduções válidas", () => {
  const allWin = WINDOWS_SHORTCUT_GROUPS.flatMap((g) => g.items);
  const byId = new Map(allWin.map((item) => [item.id, item]));

  const requiredIds = [
    "ctrl-alt-del",
    "task-manager",
    "win-l",
    "win-x",
    "win-i",
    "win-pause",
    "win-start",
    "alt-tab",
    "win-tab",
    "win-d",
    "win-m",
    "alt-f4",
    "win-up",
    "win-left",
    "win-right",
    "win-ctrl-d",
    "win-ctrl-left",
    "win-ctrl-right",
    "win-e",
    "win-r",
    "win-s",
    "win-v",
    "win-p",
    "win-shift-s",
    "print-screen",
    "alt-print-screen",
    "shift-f10",
    "copy",
    "paste",
    "cut",
    "undo",
    "select-all",
    "refresh",
  ];
  for (const id of requiredIds) {
    assert.ok(byId.has(id), `faltando atalho Windows obrigatório: ${id}`);
  }
  assert.equal(byId.get("ctrl-alt-del")?.sas, true);

  for (const group of [...WINDOWS_SHORTCUT_GROUPS, ...LINUX_SHORTCUT_GROUPS, ...MAC_SHORTCUT_GROUPS]) {
    assert.ok(group.title in pt && group.title in en && group.title in zh, `título ausente em locales: ${group.title}`);
    for (const item of group.items) {
      assert.ok(item.codes.length > 0, `atalho sem códigos: ${item.id}`);
      assert.ok(item.keysDisplay.length > 0, `atalho sem badges: ${item.id}`);
      assert.ok(item.label in pt && item.label in en && item.label in zh, `label ausente em locales: ${item.label}`);
    }
  }

  assert.equal(shortcutGroupsFor("windows", ""), WINDOWS_SHORTCUT_GROUPS);
  assert.equal(shortcutGroupsFor(null, "Windows 11 Pro"), WINDOWS_SHORTCUT_GROUPS);
  assert.equal(shortcutGroupsFor("mac", ""), MAC_SHORTCUT_GROUPS);
  assert.equal(shortcutGroupsFor("linux", ""), LINUX_SHORTCUT_GROUPS);
});
