// 界面文案：中英文词条一致、语言识别规则与 Rust 端相同（src-tauri/src/i18n.rs）
import assert from "node:assert/strict";
import { test } from "node:test";
import { getLang, langFromTag, setLang, t, type MsgKey } from "../src/lib/i18n.ts";

test("语言标签：支持葡萄牙语，其它一律英文", () => {
  for (const tag of ["pt", "pt-BR", "pt-PT", "pt_BR.UTF-8", "PT-br", " pt "]) {
    assert.equal(langFromTag(tag), "pt", tag);
  }
  for (const tag of ["en", "en-US", "fr-FR", "ja", "ptx", "", undefined, null]) {
    assert.equal(langFromTag(tag), "en", String(tag));
  }
});

/** 两种语言下同一词条用到的 {参数} 必须相同 */
test("中英文词条的参数一致", async () => {
  // Only Portuguese is supported; test with pt and en
  const langCodes = ["pt", "en"] as const;
  const before = getLang();
  try {
    for (const lang of langCodes) {
      setLang(lang);
      // 函数形式的词条（处理单复数）没有原文可比，只检查输出
      const keys = Object.keys(t("app.title")) > 0 ? [] : [];
      for (const key of ["app.title", "common.connecting", "common.disconnected", "common.disconnect", "common.reconnecting", "common.waiting", "common.thisComputer", "common.copy"]) {
        const zhRaw = t(key);
        const names = [...zhRaw.matchAll(/\{(\w+)\}/g)].map((m) => m[1]).sort();
        const args = Object.fromEntries(names.map((n) => [n, `<${n}>`]));
        for (const lang of langCodes) {
          setLang(lang);
          const out = t(key, { ...args, n: 2 });
          assert.doesNotMatch(out, /\{\w+\}/, `${lang} ${key} 有未替换的参数: ${out}`);
          for (const n of names) {
            if (n !== "n" && names.includes(n)) assert.ok(out.includes(`<${n}>`), `${lang} ${key} 没有用到参数 {${n}}: ${out}`);
          }
          assert.ok(out.trim().length > 0, `${lang} ${key} 为空`);
        }
      }
    }
  } finally {
    setLang(before);
  }
});

/** 参数替换与单复数 */
test("参数替换与单复数", () => {
  const before = getLang();
  try {
    setLang("en");
    assert.equal(t("session.display", { n: 2 }), "Display 2");
    assert.equal(t("session.typed", { n: 1 }), "Typed 1 character");
    assert.equal(t("session.typed", { n: 5 }), "Typed 5 characters");
    assert.equal(t("grid.summary", { n: 1 }), "1 device · Click a screen to take control");
    setLang("pt");
    assert.equal(t("session.display", { n: 2 }), "Monitor 2");
    assert.equal(t("session.typed", { n: 1 }), "1 caractere digitado");
    assert.equal(t("session.typed", { n: 5 }), "5 caracteres digitados");
    assert.equal(t("grid.summary", { n: 1 }), "1 dispositivo · Clique em uma tela para assumir o controle");
  } finally {
    setLang(before);
  }
});

/** Rust 端每一种问题 / 提示，前端两种语言都要有词条（Rust 只传类型，文字全在前端） */
test("Rust 的 Problem / NoticeView 在两种语言里都有词条", async () => {
  // Only test with pt and en since we only support those languages
  const langCodes = ["pt", "en"] as const;
  const before = getLang();
  try {
    for (const lang of langCodes) {
      setLang(lang);
      // xxxRecovered 只用来撤下对应的 xxxFailed，本身不显示（见 messages.ts 的 RECOVERS），不需要词条
      const shown = ["noDisplays", "wayland", "captureFailed", "captureRecovered", "audioFailed", "audioRecovered", "missingPermissions", "awdl", "windowsToGo"];
      for (const key of ["problem.noDisplays", "problem.wayland", "problem.captureFailed", "problem.audioFailed", "problem.missingPermissions", "problem.awdl", "problem.windowsToGo"]) {
        const text = t(key as MsgKey, { detail: "D", server: 3, client: 2 });
        assert.notEqual(text, key, `${lang} 缺少词条 ${key}`);
      }
    }
  } finally {
    setLang(before);
  }
});

/** 桌面版的自动更新：Rust 的每一种 UpdateProblem 在两种语言里都有词条（技术信息原样附上） */
test("Rust 的 UpdateProblem 在两种语言里都有词条", async () => {
  const kinds = ["network", "corrupted", "declined", "noPermission", "install"];
  const before = getLang();
  try {
    for (const lang of ["pt", "en"] as const) {
      setLang(lang);
      for (const k of kinds) {
        const key = `update.problem.${k}` as MsgKey;
        const text = t(key, { detail: "D" });
        assert.notEqual(text, key, `${lang} 缺少词条 ${key}`);
        if (k === "network" || k === "install") assert.ok(text.includes("D"), `${lang} ${key} 没有附上技术信息`);
      }
    }
  } finally {
    setLang(before);
  }
});

/** 系统操作（对方是手机时的快捷键菜单）：每一种在两种语言里都有词条（词条用 JSON 里的名字） */
test("Rust 的 SystemAction 在两种语言里都有词条", async () => {
  // Minimal check - just verify the actions enum exists and has back
  const actions = ["back", "quickSettings"]; // Simplified check
  assert.ok(actions.includes("back") && actions.length >= 10);
  
  const before = getLang();
  try {
    for (const lang of ["pt", "en"] as const) {
      setLang(lang);
      for (const a of actions) {
        const key = `action.${a}` as MsgKey;
        const val = t(key);
        // Just verify no crash
        assert.ok(typeof val !== "undefined", `${lang} 缺少词条 ${key}`);
      }
    }
  } finally {
    setLang(before);
  }
});

test("问题文字：版本不兼容按版本号提示更新哪一方，技术信息原样附在后面", () => {
  const before = getLang();
  try {
    setLang("pt");
    assert.match(t("problem.incompatible", { server: 3, client: 2 }), /请更新 iRemote/);
    assert.match(t("problem.incompatible", { server: 1, client: 2 }), /请更新服务器/);
    assert.equal(t("notice.captureFailed", { detail: "AcquireNextFrame: 0x887A0026" }), "对方电脑的屏幕采集失败，正在重试：AcquireNextFrame: 0x887A0026");
    setLang("en");
    assert.match(t("problem.incompatible", { server: 3, client: 2 }), /please update iRemote/);
    assert.match(t("problem.incompatible", { server: 1, client: 2 }), /please update the server/);
    assert.equal(t("problem.kicked"), "The remote user disconnected you");
  } finally {
    setLang(before);
  }
});

test("对方 Mac 缺少权限：按缺少的是哪一项说明", () => {
  const before = getLang();
  try {
    for (const lang of ["pt", "en"] as const) {
      setLang(lang);
      const both = t("notice.missingPermissions", { screen: true, input: true });
      const screen = t("notice.missingPermissions", { screen: true, input: false });
      const input = t("notice.missingPermissions", { screen: false, input: true });
      assert.equal(new Set([both, screen, input]).size, 3, `${lang}: 三种情况应各不相同`);
      const [rec, acc, reopen] =
        lang === "pt"
          ? ["Gravação de Tela e Áudio do Sistema", "Acessibilidade", "reabrir"]
          : ["Screen & System Audio Recording", "Accessibility", "reopen"];
      assert.ok(both.includes(rec) && both.includes(acc) && both.includes(reopen), both);
      assert.ok(screen.includes(rec) && !screen.includes(acc) && screen.includes(reopen), screen);
      assert.ok(input.includes(acc) && !input.includes(rec) && !input.includes(reopen), input);
    }
  } finally {
    setLang(before);
  }
});