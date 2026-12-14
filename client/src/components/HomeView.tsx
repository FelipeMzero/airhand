// 主页：控制和被控放在同一个页面上。
//
// * 左边"本机"（桌面版）：别人用来控制这台电脑的控制码、配对码，谁正在控制本机（一键全部断开），要处理的问题
//   （macOS 没给权限、服务没运行……）。以前这些只在托盘菜单里；
// * 右边"连接"：输入对方的控制码去控制它（或者只开一个终端）；
// * 下面"我的设备"：连接过的设备（保存在 config.toml 里），点一下就连。
//
// 输入的内容放在 store 里（Draft），切到别的标签再回来时还在。网页版没有本机，只有连接和我的设备。
import { useCallback, useEffect, useRef, useState } from "react";
import { api, toProblem, type HostDirectoryEntry, type HostState, type Problem, type SavedDevice } from "../lib/api";
import {
  cancelConnect,
  fmtCode,
  forgetDevice,
  hostAction,
  openSession,
  openTerminal,
  renameDevice,
  resetDraft,
  restoreDevice,
} from "../lib/actions";
import { bestCodec } from "../lib/codec";
import { deviceTitle, matchDevice, relativeTime } from "../lib/devices";
import { mergeDirectoryWithLan } from "../lib/directory";
import { getLang, useT, type MsgKey } from "../lib/i18n";
import { problemText, sessionStateText } from "../lib/messages";
import { CODEC_LABEL, PRESETS, matchPreset, presetDesc, presetName, presetSettings } from "../lib/presets";
import type { RemoteSession } from "../lib/session";
import { isDesktop, store, useSession, useStore, type Draft } from "../lib/store";
import { SELF_CONNECT_ERROR, isSelfHostEntry, isSelfInternalQuery, isSelfSavedDevice } from "../lib/selfTarget";
import { ExternalHomeView } from "./ExternalHomeView";
import {
  IconCheck,
  IconClose,
  IconCopy,
  IconDownload,
  IconInfo,
  IconKey,
  IconPencil,
  IconRefresh,
  IconSearch,
  IconTerminal,
  IconWarn,
} from "./Icons";

/** 这些问题要用户输入配对码、服务器免值守密码或请求对方确认（对方的身份变了也是：重新配对才认新的身份） */
const PAIRING_PROBLEMS = new Set([
  "pairingRequired",
  "pairingFailed",
  "pairingUnavailable",
  "hostKeyChanged",
  "invalidUnattendedPassword",
  "consentDenied",
  "consentTimeout",
  "consentUnavailable",
]);

export function HomeView() {
  const app = useStore((s) => s.app);
  const homeMode = useStore((s) => s.homeMode);
  const host = useStore((s) => s.host);
  if (app?.edition === "external" || (api.externalEngineStatus && homeMode === "external")) {
    return <ExternalHomeView />;
  }
  // 桌面版：本机的卡片（读到状态之前先占着位置，页面不会跳一下）。调试构建只当控制端时没有
  const showHost = !!api.host && (host === null || host.available);
  return (
    <div className="home">
      <div className="home-inner">
        <OtaUpdateBanner />
        <div className={`home-hero ${showHost ? "" : "single"}`}>
          {showHost && <ThisDevice host={host} />}
          <ConnectCard />
        </div>
        <HostDirectory />
        <MyDevices />
      </div>
    </div>
  );
}

/** Banner discreto no topo da tela inicial quando há nova versão OTA disponível no fork */
function OtaUpdateBanner() {
  const t = useT();
  const update = useStore((s) => s.update);
  if (!update || update.state !== "available" || !api.updates) return null;
  const { release } = update;
  return (
    <div className="ota-banner" role="status">
      <div className="ota-banner-text">
        <IconDownload size={16} />
        <span>
          <strong>{t("update.bannerTitle", { version: `v${release.version}` })}</strong>
          {release.notes && (
            <span className="ota-banner-snippet"> — {release.notes.split("\n")[0].slice(0, 120)}</span>
          )}
        </span>
      </div>
      <div className="ota-banner-actions">
        <button
          type="button"
          className="ghost-btn small"
          onClick={() => store.openSettings("updates")}
        >
          {t("update.whatsNew")}
        </button>
        <button
          type="button"
          className="primary-btn small"
          onClick={() => void api.updates?.install()}
        >
          {t("update.bannerAction")}
        </button>
      </div>
    </div>
  );
}

/** 复制到剪贴板，复制好了在那里显示一会儿"已复制" */
function useCopy(): [string | null, (what: string, text: string) => void] {
  const [copied, setCopied] = useState<string | null>(null);
  useEffect(() => {
    if (!copied) return;
    const timer = window.setTimeout(() => setCopied(null), 1600);
    return () => clearTimeout(timer);
  }, [copied]);
  const copy = (what: string, text: string) =>
    void navigator.clipboard?.writeText(text).then(
      () => setCopied(what),
      () => {},
    );
  return [copied, copy];
}

/** 123456 → 123 456 */
const split = (code: string) => `${code.slice(0, 3)} ${code.slice(3)}`;

// ───────────────────────── 本机 ─────────────────────────

type Tone = "good" | "warn" | "bad" | "muted";

/** 本机现在能不能被控制（卡片右上角） */
function hostStatus(h: HostState | null): { tone: Tone; label: MsgKey } {
  if (!h) return { tone: "muted", label: "host.status.starting" };
  if (h.runtime === "stopped") return { tone: "bad", label: "host.status.stopped" };
  if (h.runtime === "starting") return { tone: "warn", label: "host.status.starting" };
  if (h.runtime === "elsewhere") return { tone: "muted", label: "host.status.elsewhere" };
  if (h.server.state === "connected" && h.code) return { tone: "good", label: "host.status.online" };
  if (h.server.state === "disconnected") return { tone: "bad", label: "host.status.offline" };
  return { tone: "warn", label: "host.status.connecting" };
}

function ThisDevice({ host }: { host: HostState | null }) {
  const t = useT();
  const app = useStore((s) => s.app);
  const name = app?.hostname || t("common.thisComputer");
  const status = hostStatus(host);
  const running = host?.runtime === "running";
  return (
    <section className="card host-card" aria-labelledby="host-title">
      <header className="card-head">
        <div className="card-heading">
          <div className="eyebrow">{t("host.title")}</div>
          <h2 id="host-title" className="card-title" title={name}>
            {name}
          </h2>
        </div>
        <span className={`status-pill ${status.tone}`}>
          <span className="dot" />
          {t(status.label)}
        </span>
      </header>
      {host && <HostAlerts host={host} />}
      {host && running && <Codes host={host} />}
      {host && running && <Controllers host={host} />}
    </section>
  );
}

/** 要本机的用户处理的问题：服务没运行、在别的用户那里、macOS 没给权限、Windows To Go */
function HostAlerts({ host }: { host: HostState }) {
  const t = useT();
  return (
    <>
      {host.runtime === "stopped" && (
        <div className="alert bad" role="alert">
          <IconWarn size={16} />
          <span className="alert-text">{t("host.stopped")}</span>
          <button className="primary-btn small" onClick={() => hostAction({ cmd: "startService" })}>
            {t("host.startService")}
          </button>
        </div>
      )}
      {host.runtime === "starting" && (
        <div className="alert" role="status">
          <span className="spinner tiny" />
          <span className="alert-text">{t("host.starting")}</span>
        </div>
      )}
      {host.runtime === "elsewhere" && (
        <div className="alert" role="status">
          <IconInfo size={16} />
          <span className="alert-text">{t("host.elsewhere")}</span>
        </div>
      )}
      {host.permissions && (
        <div className="alert warn stack" role="alert">
          <div className="alert-title">
            <IconWarn size={16} />
            {t("host.perm.title")}
          </div>
          {host.permissions.screen && (
            <div className="alert-row">
              <span>{t("host.perm.screen")}</span>
              <button className="ghost-btn small" onClick={() => hostAction({ cmd: "openPermission", pane: "screen" })}>
                {t("host.perm.open")}
              </button>
            </div>
          )}
          {host.permissions.input && (
            <div className="alert-row">
              <span>{t("host.perm.input")}</span>
              <button className="ghost-btn small" onClick={() => hostAction({ cmd: "openPermission", pane: "input" })}>
                {t("host.perm.open")}
              </button>
            </div>
          )}
        </div>
      )}
      {host.windowsToGo && (
        <div className="alert warn">
          <IconWarn size={16} />
          <span className="alert-text">{t("host.windowsToGo")}</span>
        </div>
      )}
    </>
  );
}

/** 控制码（大字，点一下复制）和配对码 */
function Codes({ host }: { host: HostState }) {
  const t = useT();
  const [copied, copy] = useCopy();
  const { code, pairing } = host;
  return (
    <div className="codes">
      <div className="code-main">
        <div className="code-label">
          <span>{t("host.code")}</span>
          <span className="code-tools">
            <button
              className="icon-btn"
              title={t("host.copyCode")}
              aria-label={t("host.copyCode")}
              disabled={!code}
              onClick={() => code && copy("code", code)}
            >
              {copied === "code" ? <IconCheck size={15} /> : <IconCopy size={15} />}
            </button>
            <button
              className="icon-btn"
              title={t("host.newCode")}
              aria-label={t("host.newCode")}
              disabled={!code}
              onClick={() => store.setConfirm({ kind: "newCode" })}
            >
              <IconRefresh size={15} />
            </button>
          </span>
        </div>
        {code ? (
          <button className={`big-code ${copied === "code" ? "copied" : ""}`} title={t("host.clickToCopy")} onClick={() => copy("code", code)}>
            {split(code)}
            <span className="copied-flag" aria-live="polite">
              {copied === "code" ? t("common.copied") : ""}
            </span>
          </button>
        ) : (
          <div className="big-code placeholder" aria-hidden>
            ––– –––
          </div>
        )}
        {!code && host.server.state === "disconnected" && (
          <p className="code-problem">{problemText(host.server.reason)}</p>
        )}
      </div>

      {host.pairingLocked ? (
        <div className="alert warn" role="alert">
          <IconWarn size={16} />
          <span className="alert-text">{t("host.pairingLocked")}</span>
          <button className="ghost-btn small" onClick={() => hostAction({ cmd: "newPairing" })}>
            {t("host.pairingLockedAction")}
          </button>
        </div>
      ) : (
        pairing && (
          <div className="pairing-row">
            <span className="pairing-icon">
              <IconKey size={15} />
            </span>
            <span className="pairing-text">
              <span className="pairing-label">{t("host.pairing")}</span>
              <span className="pairing-hint">{t("host.pairingHint")}</span>
            </span>
            <button
              className={`pairing-code ${copied === "pairing" ? "copied" : ""}`}
              title={t("host.clickToCopy")}
              onClick={() => copy("pairing", pairing)}
            >
              {copied === "pairing" ? t("common.copied") : split(pairing)}
            </button>
            <button
              className="icon-btn"
              title={t("host.newPairing")}
              aria-label={t("host.newPairing")}
              onClick={() => hostAction({ cmd: "newPairing" })}
            >
              <IconRefresh size={15} />
            </button>
          </div>
        )
      )}
    </div>
  );
}

/** 谁正在控制本机（安全码可以和对方核对），一键全部断开；没有人时说明怎么用 */
function Controllers({ host }: { host: HostState }) {
  const t = useT();
  const list = host.controllers;
  if (list.length === 0) return <p className="card-foot">{t("host.share")}</p>;
  return (
    <div className="controllers" role="status">
      <div className="controllers-head">
        <span className="dot live-ring" />
        <span className="controllers-title">{t("host.controlledBy", { n: list.length })}</span>
        <button className="danger-ghost small" onClick={() => hostAction({ cmd: "kickAll" })}>
          {t("host.kickAll")}
        </button>
      </div>
      <ul className="controller-list">
        {list.map((c) => (
          <li key={c.id} className="controller">
            <span className="avatar small">{(c.name || "?").slice(0, 1).toUpperCase()}</span>
            <span className="controller-meta">
              <span className="controller-name">
                <span className="ellipsis">{c.name || t("host.unknownDevice")}</span>
                {c.terminal && <span className="badge">{t("host.viaTerminal")}</span>}
              </span>
              <span className="controller-sub">
                {c.ip}
                {c.safety && (
                  <span title={t("host.safetyHint")}>
                    {" · "}
                    {t("host.safety", { code: c.safety })}
                  </span>
                )}
              </span>
            </span>
          </li>
        ))}
      </ul>
    </div>
  );
}

// ───────────────────────── 连接 ─────────────────────────

function ConnectCard() {
  const t = useT();
  const app = useStore((s) => s.app);
  const host = useStore((s) => s.host);
  const draft = useStore((s) => s.draft);
  const homeFocus = useStore((s) => s.homeFocus);
  const server = useStore((s) => s.server);
  const serverProblem = useStore((s) => s.serverProblem);
  const decoders = useStore((s) => s.decoders);
  const devices = useStore((s) => s.devices);
  const unattendedPassword = useStore((s) => s.unattendedPassword);
  const rememberUnattended = useStore((s) => s.rememberUnattended);
  const searchHistory = useStore((s) => s.searchHistory);
  const inputs = useRef<(HTMLInputElement | null)[]>([]);
  const [connectMode, setConnectMode] = useState<"code" | "host">("code");
  const [hostTarget, setHostTarget] = useState("");
  const [pendingDirectAddr, setPendingDirectAddr] = useState<string | null>(null);
  const [hostMatches, setHostMatches] = useState<HostDirectoryEntry[] | null>(null);
  const [hostMatchTerminal, setHostMatchTerminal] = useState(false);
  const [hostBusy, setHostBusy] = useState(false);
  const [hostError, setHostError] = useState<Problem | string | null>(null);
  const [authMode, setAuthMode] = useState<"password" | "consent" | "pairing">("password");

  const { digits, preset, pairing, busy, error } = draft;
  const unattendedAvailable = app?.unattendedEnabled !== false && !app?.unattendedPreconfigured;
  const ldapActive = !!app?.ldapEnabled;
  const pwPlaceholder = t(ldapActive ? "directory.ldapPasswordPlaceholder" : "directory.passwordPlaceholder");

  // Ao receber erro específico de pareamento ou senha (tanto no modo código quanto no modo IP/Hostname), seleciona a aba certa
  useEffect(() => {
    const activeErr = error ?? (typeof hostError === "object" ? hostError : null);
    if (!activeErr) return;
    if (activeErr.kind === "pairingFailed" || activeErr.kind === "hostKeyChanged") {
      setAuthMode("pairing");
    } else if (activeErr.kind === "consentDenied" || activeErr.kind === "consentTimeout") {
      setAuthMode("consent");
    } else if (activeErr.kind === "invalidUnattendedPassword") {
      setAuthMode("password");
    } else if (activeErr.kind === "pairingRequired") {
      setAuthMode(unattendedAvailable ? "password" : "consent");
    }
  }, [error, hostError, unattendedAvailable]);

  // 打开主页时（Ctrl+T、标签栏的 + 也是）光标放在第一个空格里；连接失败后放在最后一格，方便改
  useEffect(() => {
    const i = store.get().draft.digits.findIndex((d) => !d);
    inputs.current[i < 0 ? 5 : i]?.focus();
  }, [homeFocus]);
  useEffect(() => {
    // 要配对码时光标留在配对码里
    if (!busy && error && !PAIRING_PROBLEMS.has(error.kind)) inputs.current[5]?.focus();
  }, [busy, error]);

  // 还不知道对方支持什么：先按本机能解码的选，连上后会按双方都支持的重新选（见 RemoteSession.fitCodec）
  const codec = bestCodec(decoders);
  const code = digits.join("");
  const ready = connectMode === "code" ? /^\d{6}$/.test(code) && code[0] !== "0" : hostTarget.trim().length > 0;
  const online = server.state === "connected";
  const isBusy = busy || hostBusy;
  // 输入的是我的设备里的：告诉用户是哪台
  const known = connectMode === "code" && ready ? devices.find((d) => d.code === code) : undefined;

  // 对方要配对码（或者已经粘贴 / 输入了配对码）：显示配对码一栏
  const pairingProblem = !!error && PAIRING_PROBLEMS.has(error.kind);
  const hostNeedsAuth =
    connectMode === "host" &&
    typeof hostError === "object" &&
    hostError !== null &&
    (hostError.kind === "invalidUnattendedPassword" || hostError.kind === "unattendedDisabled");
  const showPairing = pairingProblem || pairing.length > 0 || hostNeedsAuth;
  const pairingReady = /^\d{6}$/.test(pairing);

  const setFrom = (start: number, text: string) => {
    const trimmed = text.trim();
    // Se colar IP (ex. 192.168.1.50) ou hostname (ex. SRV-TS01) na aba de código, alterna automaticamente para IP / Hostname
    if (
      start === 0 &&
      app?.unattendedEnabled !== false &&
      /[a-zA-Z.:]/.test(trimmed) &&
      !/^\d{3}\s+\d{3}$/.test(trimmed)
    ) {
      setConnectMode("host");
      setHostTarget(trimmed);
      setHostError(null);
      setHostMatches(null);
      store.patchDraft({ error: null, terminal: false });
      return;
    }
    const only = text.replace(/\D/g, "");
    if (!only) return;
    const next = [...digits];
    let i = start;
    let used = 0;
    for (const ch of only) {
      if (i > 5) break;
      next[i++] = ch;
      used++;
    }
    // 一次粘贴了控制码和配对码（12 位）：后面 6 位是配对码
    const rest = only.slice(used);
    const patch: Partial<Draft> = { digits: next, error: null, terminal: false };
    if (start === 0 && rest.length === 6) patch.pairing = rest;
    store.patchDraft(patch);
    inputs.current[Math.min(i, 5)]?.focus();
  };

  const connectByHost = async (asTerminal: boolean) => {
    const q = hostTarget.trim();
    if (!q || isBusy) return;
    if (isSelfInternalQuery(q, host?.code, app?.hostname, app?.localIps)) {
      setHostError(SELF_CONNECT_ERROR);
      return;
    }
    store.addSearchHistory(q);
    // Se o usuário digitou exatamente um código de 6 dígitos na aba IP/Hostname, conecta direto pelo código
    const bareCode = q.replace(/\s+/g, "");
    if (/^[1-9]\d{5}$/.test(bareCode)) {
      if (!online) return;
      setConnectMode("code");
      setPendingDirectAddr(null);
      const pw = unattendedPassword.trim() ? unattendedPassword : undefined;
      if (asTerminal) void openTerminal(bareCode, { unattendedPassword: pw });
      else void openSession(bareCode, presetSettings(preset, codec), { unattendedPassword: pw });
      return;
    }
    setHostBusy(true);
    setHostError(null);
    setHostMatches(null);
    setHostMatchTerminal(asTerminal);
    try {
      const pw = unattendedPassword.trim() ? unattendedPassword : null;
      const canQueryServer = online && app?.unattendedEnabled !== false && (!!app?.unattendedPreconfigured || !!pw);
      const [lanList, serverList] = await Promise.all([
        api.searchLan(q).catch(() => []),
        canQueryServer ? api.searchHosts(q, pw).catch(() => []) : Promise.resolve([]),
      ]);
      const rawList = mergeDirectoryWithLan(serverList, lanList);
      const list = rawList.filter((e) => !isSelfHostEntry(e, host?.code, app?.hostname, app?.localIps));
      if (rawList.length > 0 && list.length === 0) {
        setHostError(SELF_CONNECT_ERROR);
        return;
      }
      if (list.length === 0) {
        // Mesmo se a descoberta UDP estiver bloqueada entre VLANs, tenta conexão direta LAN por IP/hostname!
        setPendingDirectAddr(q);
        const directOpts = {
          unattendedPassword: pw,
          directAddr: q,
        };
        if (asTerminal) {
          void openTerminal(q, directOpts);
        } else {
          void openSession(q, presetSettings(preset, codec), directOpts);
        }
      } else if (list.length === 1) {
        const target = list[0];
        const useDirect = !!target.lanAddr && (!online || !target.code);
        const c = target.code ? String(target.code).padStart(6, "0") : target.lanAddr || q;
        setPendingDirectAddr(useDirect ? target.lanAddr || null : null);
        if (!useDirect) setConnectMode("code");
        const opts = {
          unattendedPassword: pw,
          ...(useDirect ? { directAddr: target.lanAddr } : {}),
        };
        if (asTerminal) {
          void openTerminal(c, opts);
        } else {
          void openSession(c, presetSettings(preset, codec), opts);
        }
      } else {
        setHostMatches(list);
      }
    } catch (e) {
      setHostError(toProblem(e));
    } finally {
      setHostBusy(false);
    }
  };

  const canConnectNow = ready && !isBusy && (connectMode === "host" || online || !!pendingDirectAddr);

  const connect = (overrideAuth?: "password" | "consent" | "pairing") => {
    if (!canConnectNow) return;
    if (connectMode === "host" && !showPairing) {
      void connectByHost(false);
      return;
    }
    const mode = overrideAuth ?? authMode;
    const targetCode = connectMode === "host" ? hostTarget.trim() : code;
    if (isSelfInternalQuery(targetCode, host?.code, app?.hostname, app?.localIps)) {
      setHostError(SELF_CONNECT_ERROR);
      return;
    }
    setHostError(null);
    const directAddr = connectMode === "host" ? (pendingDirectAddr ?? hostTarget.trim()) : null;
    const usePassword = showPairing && mode === "password";
    const useConsent = showPairing && mode === "consent";
    const usePairing = showPairing && mode === "pairing";
    void openSession(targetCode, presetSettings(preset, codec), {
      pairing: usePairing && pairingReady ? pairing : null,
      unattendedPassword: usePassword ? (unattendedPassword.trim() ? unattendedPassword : null) : showPairing ? null : undefined,
      requestConsent: useConsent,
      ...(directAddr ? { directAddr } : {}),
    });
  };

  /** 只开终端（不传画面，见 lib/terminal.ts） */
  const connectTerminal = (overrideAuth?: "password" | "consent" | "pairing") => {
    if (!canConnectNow) return;
    if (connectMode === "host" && !showPairing) {
      void connectByHost(true);
      return;
    }
    const mode = overrideAuth ?? authMode;
    const targetCode = connectMode === "host" ? hostTarget.trim() : code;
    if (isSelfInternalQuery(targetCode, host?.code, app?.hostname, app?.localIps)) {
      setHostError(SELF_CONNECT_ERROR);
      return;
    }
    setHostError(null);
    const directAddr = connectMode === "host" ? (pendingDirectAddr ?? hostTarget.trim()) : null;
    const usePassword = showPairing && mode === "password";
    const useConsent = showPairing && mode === "consent";
    const usePairing = showPairing && mode === "pairing";
    void openTerminal(targetCode, {
      pairing: usePairing && pairingReady ? pairing : null,
      unattendedPassword: usePassword ? (unattendedPassword.trim() ? unattendedPassword : null) : showPairing ? null : undefined,
      requestConsent: useConsent,
      ...(directAddr ? { directAddr } : {}),
    });
  };

  /** 回车：接着最近一次的连法（要配对码时输完配对码按回车） */
  const enter = () => (draft.terminal && connectMode === "code" ? connectTerminal() : connect());

  return (
    <section className="card connect-card" aria-labelledby="connect-title">
      <header className="card-head">
        <div className="card-heading">
          <div className="eyebrow">{t("connect.eyebrow")}</div>
          <h2 id="connect-title" className="card-title">
            {t("connect.title")}
          </h2>
        </div>
        <div className="segmented small" role="group" aria-label={t("connect.title")}>
            <button
              type="button"
              className={connectMode === "code" ? "active" : ""}
              aria-pressed={connectMode === "code"}
              disabled={isBusy}
              onClick={() => {
                setConnectMode("code");
                setPendingDirectAddr(null);
                setHostMatches(null);
                setHostError(null);
                store.patchDraft({ terminal: false });
              }}
            >
              {t("connect.modeCode")}
            </button>
            <button
              type="button"
              className={connectMode === "host" ? "active" : ""}
              aria-pressed={connectMode === "host"}
              disabled={isBusy}
              onClick={() => {
                setConnectMode("host");
                store.patchDraft({ error: null, terminal: false });
              }}
            >
              {t("connect.modeHost")}
            </button>
          </div>
      </header>

      {connectMode === "code" ? (
      <div className="field">
        <div className="field-label">
          <span>
            {t("connect.code")}
            {known && <span className="field-known">{t("devices.known", { name: deviceTitle(known) })}</span>}
          </span>
          {code.length > 0 && !busy && (
            <button className="text-btn" onClick={() => (resetDraft(), inputs.current[0]?.focus())}>
              {t("connect.clear")}
            </button>
          )}
        </div>
        <div
          className={`code-inputs ${error ? "invalid" : ""}`}
          onPaste={(e) => (e.preventDefault(), setFrom(0, e.clipboardData.getData("text")))}
        >
          {digits.map((d, i) => (
            <input
              key={i}
              ref={(el) => {
                inputs.current[i] = el;
              }}
              className={`code-box ${d ? "filled" : ""} ${i === 3 ? "gap" : ""}`}
              value={d}
              inputMode="numeric"
              autoComplete="off"
              maxLength={1}
              disabled={busy}
              aria-label={`${t("connect.code")} ${i + 1}`}
              onFocus={(e) => e.target.select()}
              onChange={(e) => {
                const v = e.target.value;
                if (v.length > 1) return setFrom(i, v);
                if (/^\d$/.test(v)) setFrom(i, v);
              }}
              onKeyDown={(e) => {
                if (e.key === "Backspace") {
                  e.preventDefault();
                  const next = [...digits];
                  if (next[i]) next[i] = "";
                  else if (i > 0) {
                    next[i - 1] = "";
                    inputs.current[i - 1]?.focus();
                  }
                  store.patchDraft({ digits: next, error: null });
                } else if (e.key === "Delete") {
                  e.preventDefault();
                  const next = [...digits];
                  next[i] = "";
                  store.patchDraft({ digits: next, error: null });
                } else if (e.key === "ArrowLeft" && i > 0) inputs.current[i - 1]?.focus();
                else if (e.key === "ArrowRight" && i < 5) inputs.current[i + 1]?.focus();
                else if (e.key === "Home") inputs.current[0]?.focus();
                else if (e.key === "End") inputs.current[5]?.focus();
                else if (e.key === "Enter") enter();
              }}
            />
          ))}
        </div>
        <div className="field-hint">{t("connect.hint")}</div>
      </div>
      ) : (
        <div className="field">
          <label className="field-label" htmlFor="connect-host-input">
            <span>{t("connect.hostLabel")}</span>
          </label>
          <input
            id="connect-host-input"
            list="iremote-search-history"
            className={`text-input ${hostError ? "invalid" : ""}`}
            value={hostTarget}
            placeholder={t("connect.hostPlaceholder")}
            autoComplete="off"
            disabled={isBusy}
            autoFocus
            onChange={(e) => {
              setHostTarget(e.target.value);
              setPendingDirectAddr(null);
              setHostError(null);
              setHostMatches(null);
            }}
            onKeyDown={(e) => {
              if (e.key === "Enter") enter();
            }}
          />
          {searchHistory.filter((item) => !isSelfInternalQuery(item, host?.code, app?.hostname, app?.localIps)).length > 0 && (
            <datalist id="iremote-search-history">
              {searchHistory
                .filter((item) => !isSelfInternalQuery(item, host?.code, app?.hostname, app?.localIps))
                .map((item) => (
                  <option key={item} value={item} />
                ))}
            </datalist>
          )}
          <div className="field-hint">{t("connect.hostHint")}</div>
          {hostMatches && hostMatches.length > 1 && (
            <div className="station-picker">
              <div className="station-picker-head">{t("connect.pickStation")}</div>
              <div className="station-picker-list">
                {hostMatches.map((entry) => {
                  const station = entry.station
                    ? entry.sessionId !== null
                      ? `${entry.station} #${entry.sessionId}`
                      : entry.station
                    : entry.sessionId !== null
                      ? t("directory.session", { id: entry.sessionId })
                      : "";
                  const c = entry.code ? String(entry.code).padStart(6, "0") : entry.lanAddr || entry.name;
                  const useDirect = !!entry.lanAddr && (!online || !entry.code);
                  return (
                    <div key={`${entry.code}-${entry.lanAddr || entry.peerIp}`} className="station-picker-item">
                      <button
                        type="button"
                        className="station-picker-main"
                        disabled={isBusy || (!online && !useDirect)}
                        onClick={() => {
                          setHostMatches(null);
                          setPendingDirectAddr(useDirect ? entry.lanAddr || null : null);
                          if (!useDirect) setConnectMode("code");
                          const pw = unattendedPassword.trim() ? unattendedPassword : null;
                          const opts = {
                            unattendedPassword: pw,
                            ...(useDirect ? { directAddr: entry.lanAddr } : {}),
                          };
                          if (hostMatchTerminal) {
                            void openTerminal(c, opts);
                          } else {
                            void openSession(c, presetSettings(preset, codec), opts);
                          }
                        }}
                      >
                        <span className="device-name">{entry.name}</span>
                        {entry.lanDirect && <span className="badge lan">{t("lan.badge")}</span>}
                        {station && <span className="badge">{station}</span>}
                        {(entry.displayName || entry.username) && (
                          <span className="station-picker-user">{entry.displayName || entry.username}</span>
                        )}
                        <span className="directory-ip">{entry.localIps[0] || entry.peerIp}</span>
                      </button>
                      <button
                        type="button"
                        className="icon-btn"
                        disabled={isBusy || (!online && !useDirect)}
                        title={t("directory.terminal")}
                        aria-label={t("directory.terminal")}
                        onClick={() => {
                          setHostMatches(null);
                          setPendingDirectAddr(useDirect ? entry.lanAddr || null : null);
                          if (!useDirect) setConnectMode("code");
                          const pw = unattendedPassword.trim() ? unattendedPassword : null;
                          void openTerminal(c, {
                            unattendedPassword: pw,
                            ...(useDirect ? { directAddr: entry.lanAddr } : {}),
                          });
                        }}
                      >
                        <IconTerminal size={14} />
                      </button>
                    </div>
                  );
                })}
              </div>
            </div>
          )}
        </div>
      )}

      {showPairing && (
        <div className="field">
          <div className="segmented" role="group" aria-label={t("connect.unattendedPassword")}>
            <button
              type="button"
              className={authMode === "password" ? "active" : ""}
              aria-pressed={authMode === "password"}
              disabled={isBusy}
              onClick={() => setAuthMode("password")}
            >
              {t("connect.authPassword")}
            </button>
            <button
              type="button"
              className={authMode === "consent" ? "active" : ""}
              aria-pressed={authMode === "consent"}
              disabled={isBusy}
              onClick={() => setAuthMode("consent")}
            >
              {t("connect.authConsent")}
            </button>
            <button
              type="button"
              className={authMode === "pairing" ? "active" : ""}
              aria-pressed={authMode === "pairing"}
              disabled={isBusy}
              onClick={() => setAuthMode("pairing")}
            >
              {t("connect.authPairing")}
            </button>
          </div>
          {authMode === "password" ? (
            <>
              <label className="field-label" htmlFor="connect-unattended-pw">
                <span>{t("connect.unattendedPassword")}</span>
                {unattendedPassword.trim().length > 0 && (
                  <button
                    type="button"
                    className="text-btn"
                    disabled={isBusy}
                    onClick={() => store.clearUnattendedPassword()}
                  >
                    {t("connect.forgetPassword")}
                  </button>
                )}
              </label>
              <input
                id="connect-unattended-pw"
                type="password"
                className={`text-input ${
                  error?.kind === "invalidUnattendedPassword" ||
                  (typeof hostError === "object" && hostError?.kind === "invalidUnattendedPassword")
                    ? "invalid"
                    : ""
                }`}
                value={unattendedPassword}
                autoComplete="off"
                placeholder={pwPlaceholder}
                disabled={isBusy}
                autoFocus={pairingProblem || hostNeedsAuth}
                onChange={(e) => store.setUnattendedPassword(e.target.value)}
                onKeyDown={(e) => {
                  if (e.key === "Enter") enter();
                }}
              />
              <label className="remember-check">
                <input
                  type="checkbox"
                  checked={rememberUnattended}
                  disabled={isBusy}
                  onChange={(e) => store.setRememberUnattended(e.target.checked)}
                />
                <span>{t("connect.rememberPassword")}</span>
              </label>
              <div className="field-hint">{t("connect.unattendedHint")}</div>
            </>
          ) : authMode === "consent" ? (
            <div className="consent-request-box">
              <div className="field-hint">{t("connect.consentHint")}</div>
              <button
                type="button"
                className="primary-btn"
                disabled={!canConnectNow}
                onClick={() => (draft.terminal ? connectTerminal("consent") : connect("consent"))}
              >
                {isBusy && <span className="spinner tiny" />}
                <span>{isBusy ? t("connect.waitingConsent") : t("connect.requestConsentBtn")}</span>
              </button>
            </div>
          ) : (
            <>
              <label className="field-label" htmlFor="connect-pairing">
                <span>{t("connect.pairing")}</span>
              </label>
              <input
                id="connect-pairing"
                className={`pairing-input ${pairingProblem && !pairingReady ? "invalid" : ""}`}
                value={pairing}
                inputMode="numeric"
                autoComplete="off"
                maxLength={7}
                placeholder="000 000"
                disabled={isBusy}
                autoFocus={pairingProblem}
                onChange={(e) => store.patchDraft({ pairing: e.target.value.replace(/\D/g, "").slice(0, 6) })}
                onKeyDown={(e) => {
                  if (e.key === "Enter") enter();
                }}
              />
              <div className="field-hint">{t("connect.pairingHint")}</div>
            </>
          )}
        </div>
      )}

      <div className="field">
        <div className="field-label">
          <span>{t("connect.quality")}</span>
        </div>
        <div className="segmented presets" role="group" aria-label={t("connect.quality")}>
          {PRESETS.map((p) => (
            <button
              key={p.id}
              className={preset === p.id ? "active" : ""}
              aria-pressed={preset === p.id}
              title={presetDesc(p.id)}
              onClick={() => store.patchDraft({ preset: p.id })}
              disabled={isBusy}
            >
              {presetName(p.id)}
            </button>
          ))}
        </div>
        <div className="field-hint">
          {presetDesc(preset)} · {t("connect.prefer", { codec: CODEC_LABEL[codec] })}
        </div>
      </div>

      {error && (
        <div className="alert bad" role="alert">
          <IconWarn size={16} />
          <span className="alert-text">{problemText(error)}</span>
        </div>
      )}
      {hostError && (
        <div className="alert bad" role="alert">
          <IconWarn size={16} />
          <span className="alert-text">{typeof hostError === "string" ? hostError : problemText(hostError)}</span>
        </div>
      )}
      {/* 连不上服务器：说明为什么连接按钮不能点（会自动重试，重试期间也留着） */}
      {!online && serverProblem && (
        <div className="alert" role="status">
          <span className={`dot ${server.state === "connecting" ? "connecting" : "closed"}`} />
          <span className="alert-text">
            {problemText(serverProblem)}
            <span className="alert-sub">{t(server.state === "connecting" ? "server.retrying" : "server.retryLater")}</span>
          </span>
        </div>
      )}

      <div className="card-actions">
        <button className="primary-btn large" disabled={!canConnectNow} onClick={() => connect()}>
          {isBusy && !draft.terminal && <span className="spinner" />}
          <span>
            {isBusy
              ? authMode === "consent" && showPairing
                ? t("connect.waitingConsent")
                : t("connect.busy")
              : !online && connectMode === "code"
                ? t("connect.waitServer")
                : t("connect.go")}
          </span>
        </button>
        {busy ? (
          <button className="ghost-btn large" onClick={cancelConnect}>
            {t("connect.cancel")}
          </button>
        ) : (
          // 只想跑命令行程序：不传画面，开一个终端
          <button className="ghost-btn large" disabled={!canConnectNow} title={t("connect.terminalTip")} onClick={() => connectTerminal()}>
            <IconTerminal size={17} />
            <span>{t("connect.terminal")}</span>
          </button>
        )}
      </div>
    </section>
  );
}

// ───────────────────────── Diretório / Acesso não supervisionado ─────────────────────────

function matchesDirectoryQuery(entry: HostDirectoryEntry, q: string): boolean {
  const trimmed = q.trim().toLowerCase();
  if (!trimmed) return true;
  const codeStr = String(entry.code).padStart(6, "0");
  const hay = [
    entry.name,
    entry.dnsName,
    entry.os,
    entry.peerIp,
    ...entry.localIps,
    entry.station,
    entry.username,
    entry.displayName,
    entry.department,
    codeStr,
    fmtCode(codeStr),
    entry.sessionId !== null ? `#${entry.sessionId}` : "",
  ]
    .filter(Boolean)
    .join(" ")
    .toLowerCase();
  return trimmed.split(/\s+/).every((tok) => hay.includes(tok));
}

function isRdsEntry(entry: HostDirectoryEntry): boolean {
  return (
    entry.sessionId !== null ||
    /rdp|server/i.test(entry.station || "") ||
    /server/i.test(entry.os || "")
  );
}

/** Busca de computadores e estações online por IP local, hostname, usuário, estação RDS ou código. */
function HostDirectory() {
  const t = useT();
  const app = useStore((s) => s.app);
  const host = useStore((s) => s.host);
  const server = useStore((s) => s.server);
  const sessions = useStore((s) => s.sessions);
  const favorites = useStore((s) => s.favorites);
  const busy = useStore((s) => s.draft.busy);
  const preset = useStore((s) => s.draft.preset);
  const decoders = useStore((s) => s.decoders);
  const unattendedPassword = useStore((s) => s.unattendedPassword);
  const rememberUnattended = useStore((s) => s.rememberUnattended);
  const unattendedPreloaded = useStore((s) => s.unattendedPreloaded);
  const cachedDirectory = useStore((s) => s.cachedDirectory);

  const [query, setQuery] = useState("");
  const [filter, setFilter] = useState<"all" | "rds" | "active" | "favorites">("all");
  const [autoRefresh, setAutoRefresh] = useState(false);
  const [results, setResults] = useState<HostDirectoryEntry[] | null>(cachedDirectory?.entries ?? null);
  const [loading, setLoading] = useState(false);
  const [lanLoading, setLanLoading] = useState(false);
  const [error, setError] = useState<Problem | null>(null);
  const [copiedKey, copyText] = useCopy();
  const autoLoaded = useRef(false);

  const online = server.state === "connected";
  const preconfigured = !!app?.unattendedPreconfigured;
  const ldapActive = !!app?.ldapEnabled;
  const serverDisabled = online && app?.unattendedEnabled === false;
  const canSearch = online && !loading && !serverDisabled && (preconfigured || unattendedPassword.trim().length > 0);

  const runSearch = useCallback(
    async (q: string, pw: string) => {
      setLoading(true);
      setError(null);
      try {
        const [serverList, lanList] = await Promise.all([
          api.searchHosts(q, pw.trim() ? pw : null),
          api.searchLan(q).catch(() => []),
        ]);
        const merged = mergeDirectoryWithLan(serverList, lanList).filter(
          (e) => !isSelfHostEntry(e, host?.code, app?.hostname, app?.localIps),
        );
        setResults(merged);
        if (!q.trim()) store.setCachedDirectory(merged);
      } catch (e) {
        setError(toProblem(e));
      } finally {
        setLoading(false);
      }
    },
    [],
  );

  const runLanScan = useCallback(async (q: string) => {
    setLanLoading(true);
    setError(null);
    try {
      const lanList = await api.searchLan(q);
      setResults((prev) => mergeDirectoryWithLan(prev?.filter((e) => !e.lanDirect || e.code !== 0) ?? [], lanList));
    } catch (e) {
      setError(toProblem(e));
    } finally {
      setLanLoading(false);
    }
  }, []);

  // Carrega a lista automaticamente SOMENTE se o console tiver senha pré-configurada ou carregada do armazenamento salvo na inicialização
  // (nunca dispara ao digitar o primeiro caractere no campo de senha!).
  useEffect(() => {
    if (!online || serverDisabled || autoLoaded.current) return;
    if (preconfigured || unattendedPreloaded) {
      autoLoaded.current = true;
      void runSearch("", store.get().unattendedPassword);
    }
  }, [online, serverDisabled, preconfigured, unattendedPreloaded, runSearch]);

  // Atualização automática opcional a cada 15 segundos
  useEffect(() => {
    if (!autoRefresh || !online || serverDisabled || results === null) return;
    const id = window.setInterval(() => {
      const pw = store.get().unattendedPassword;
      if (preconfigured || pw.trim().length > 0) {
        void runSearch(query, pw);
      }
    }, 15_000);
    return () => clearInterval(id);
  }, [autoRefresh, online, serverDisabled, results, preconfigured, query, runSearch]);

  const openMap = new Map(sessions.filter(isDesktop).map((s) => [s.code, s]));
  const favSet = new Set(favorites);
  const connectDisabled = busy || !online;
  const codec = bestCodec(decoders);

  const connectEntry = (entry: HostDirectoryEntry) => {
    if (isSelfHostEntry(entry, host?.code, app?.hostname, app?.localIps)) return;
    const useDirect = !!entry.lanAddr && (!online || !entry.code);
    const codeStr = entry.code ? String(entry.code).padStart(6, "0") : entry.lanAddr || entry.name;
    void openSession(codeStr, presetSettings(preset, codec), {
      unattendedPassword: unattendedPassword.trim() ? unattendedPassword : null,
      ...(useDirect ? { directAddr: entry.lanAddr } : {}),
    });
  };

  const terminalEntry = (entry: HostDirectoryEntry) => {
    if (isSelfHostEntry(entry, host?.code, app?.hostname, app?.localIps)) return;
    const useDirect = !!entry.lanAddr && (!online || !entry.code);
    const codeStr = entry.code ? String(entry.code).padStart(6, "0") : entry.lanAddr || entry.name;
    void openTerminal(codeStr, {
      unattendedPassword: unattendedPassword.trim() ? unattendedPassword : null,
      ...(useDirect ? { directAddr: entry.lanAddr } : {}),
    });
  };

  // Filtra instantaneamente os resultados carregados enquanto digita (e ordena favoritos no topo)
  const localMatched = (results ?? [])
    .filter((e) => !isSelfHostEntry(e, host?.code, app?.hostname, app?.localIps))
    .filter((e) => matchesDirectoryQuery(e, query));
  const rdsCount = localMatched.filter(isRdsEntry).length;
  const activeCount = localMatched.filter((e) => e.sessions > 0).length;
  const favCount = localMatched.filter((e) => favSet.has(String(e.code).padStart(6, "0"))).length;

  const filtered = localMatched
    .filter((entry) => {
      if (filter === "rds") return isRdsEntry(entry);
      if (filter === "active") return entry.sessions > 0;
      if (filter === "favorites") return favSet.has(String(entry.code).padStart(6, "0"));
      return true;
    })
    .sort(
      (a, b) =>
        Number(favSet.has(String(b.code).padStart(6, "0"))) -
        Number(favSet.has(String(a.code).padStart(6, "0"))),
    );

  return (
    <section className="card directory-card" aria-labelledby="directory-title">
      <div className="section-head directory-head">
        <div className="directory-heading">
          <h2 id="directory-title" className="section-title">
            {t("directory.title")}
            {results !== null && <span className="count">{filtered.length}</span>}
          </h2>
          <span className="section-hint">{t("directory.hint")}</span>
        </div>
        <div className="directory-pills">
          {ldapActive && (
            <span className="status-pill good">
              <span className="dot" />
              {t("directory.ldapActive")}
            </span>
          )}
          {preconfigured && (
            <span className="status-pill good">
              <span className="dot" />
              {t("directory.preconfigured")}
            </span>
          )}
        </div>
      </div>

      {serverDisabled ? (
        <div className="alert" role="status">
          <IconInfo size={16} />
          <span className="alert-text">{t("directory.disabled")}</span>
        </div>
      ) : (
        <>
          <form
            className="directory-bar"
            onSubmit={(e) => {
              e.preventDefault();
              if (canSearch) void runSearch(query, unattendedPassword);
            }}
          >
            <label className="search directory-query">
              <IconSearch size={15} />
              <input
                value={query}
                placeholder={t("directory.queryPlaceholder")}
                aria-label={t("directory.queryPlaceholder")}
                onChange={(e) => setQuery(e.target.value)}
              />
            </label>
            {!preconfigured && (
              <label className="search directory-pw">
                <IconKey size={15} />
                <input
                  type="password"
                  value={unattendedPassword}
                  placeholder={t(ldapActive ? "directory.ldapPasswordPlaceholder" : "directory.passwordPlaceholder")}
                  aria-label={t(ldapActive ? "directory.ldapPasswordPlaceholder" : "directory.passwordPlaceholder")}
                  autoComplete="off"
                  disabled={!online}
                  onChange={(e) => store.setUnattendedPassword(e.target.value)}
                />
              </label>
            )}
            <button type="submit" className="primary-btn directory-btn" disabled={!canSearch}>
              {loading ? <span className="spinner tiny" /> : <IconSearch size={14} />}
              <span>{loading ? t("directory.searching") : t("directory.search")}</span>
            </button>
            <button
              type="button"
              className="ghost-btn directory-btn"
              disabled={lanLoading}
              title={t("lan.scan")}
              onClick={() => void runLanScan(query)}
            >
              {lanLoading ? <span className="spinner tiny" /> : <IconRefresh size={14} />}
              <span>{lanLoading ? t("lan.scanning") : t("lan.scan")}</span>
            </button>
            {results !== null && (
              <>
                <button
                  type="button"
                  className="icon-btn"
                  title={t("directory.refresh")}
                  aria-label={t("directory.refresh")}
                  disabled={!canSearch}
                  onClick={() => void runSearch(query, unattendedPassword)}
                >
                  <IconRefresh size={15} />
                </button>
                <button
                  type="button"
                  className={`filter-pill ${autoRefresh ? "active" : ""}`}
                  aria-pressed={autoRefresh}
                  title={t("directory.autoRefresh")}
                  onClick={() => setAutoRefresh((v) => !v)}
                >
                  {t("directory.autoRefresh")}
                </button>
              </>
            )}
          </form>

          {!preconfigured && (
            <div className="remember-row">
              <label className="remember-check">
                <input
                  type="checkbox"
                  checked={rememberUnattended}
                  disabled={!online}
                  onChange={(e) => store.setRememberUnattended(e.target.checked)}
                />
                <span>{t("connect.rememberPassword")}</span>
              </label>
              {unattendedPassword.trim().length > 0 && (
                <button
                  type="button"
                  className="text-btn"
                  onClick={() => store.clearUnattendedPassword()}
                >
                  {t("connect.forgetPassword")}
                </button>
              )}
            </div>
          )}

          {error && (
            <div className="alert bad" role="alert">
              <IconWarn size={16} />
              <span className="alert-text">{problemText(error)}</span>
            </div>
          )}

          {results !== null && results.length > 0 && (
            <div className="directory-filters" role="group" aria-label={t("directory.title")}>
              <button
                type="button"
                className={`filter-pill ${filter === "all" ? "active" : ""}`}
                aria-pressed={filter === "all"}
                onClick={() => setFilter("all")}
              >
                {t("directory.filterAll")} ({localMatched.length})
              </button>
              <button
                type="button"
                className={`filter-pill ${filter === "rds" ? "active" : ""}`}
                aria-pressed={filter === "rds"}
                onClick={() => setFilter("rds")}
              >
                {t("directory.filterRds")} ({rdsCount})
              </button>
              <button
                type="button"
                className={`filter-pill ${filter === "active" ? "active" : ""}`}
                aria-pressed={filter === "active"}
                onClick={() => setFilter("active")}
              >
                {t("directory.filterActive")} ({activeCount})
              </button>
              <button
                type="button"
                className={`filter-pill ${filter === "favorites" ? "active" : ""}`}
                aria-pressed={filter === "favorites"}
                onClick={() => setFilter("favorites")}
              >
                ★ {t("directory.filterFavorites")} ({favCount})
              </button>
            </div>
          )}

          {results === null ? (
            !error && (
              <p className="devices-empty">
                {loading || preconfigured ? t("directory.loading") : t("directory.prompt")}
              </p>
            )
          ) : filtered.length === 0 ? (
            <p className="devices-empty">{t("directory.empty")}</p>
          ) : (
            <div className="directory-grid">
              {filtered.map((entry) => {
                const codeStr = entry.code ? String(entry.code).padStart(6, "0") : entry.lanAddr || entry.name;
                const openSess = openMap.get(codeStr);
                const pinned = favSet.has(codeStr);
                const off = (busy || (!online && !entry.lanAddr)) && !openSess;
                const primaryIp = entry.localIps[0] || entry.peerIp;
                const ipText = entry.localIps.length > 0 ? entry.localIps.join(", ") : entry.peerIp;
                const stationLabel = entry.station
                  ? entry.sessionId !== null
                    ? `${entry.station} · #${entry.sessionId}`
                    : entry.station
                  : entry.sessionId !== null
                    ? t("directory.session", { id: entry.sessionId })
                    : null;
                const personLabel =
                  entry.displayName && entry.username && entry.displayName.toLowerCase() !== entry.username.toLowerCase()
                    ? `${entry.displayName} (${entry.username})`
                    : entry.displayName || entry.username;
                return (
                  <div key={`${entry.code}-${entry.lanAddr || entry.peerIp}`} className={`directory-item ${openSess ? "open" : ""}`}>
                    <div className="directory-main">
                      <span className={`avatar ${openSess ? `on ${openSess.state}` : "on live"}`}>
                        {(entry.name || "?").slice(0, 1).toUpperCase()}
                      </span>
                      <div className="directory-meta">
                        <div className="directory-title-row">
                          <span className="device-name" title={entry.dnsName || entry.name}>
                            {pinned && <span className="fav-star" aria-hidden="true">★ </span>}
                            {entry.name || fmtCode(codeStr)}
                          </span>
                          {entry.lanDirect && <span className="badge lan">{t("lan.badge")}</span>}
                          {entry.department && <span className="badge">{entry.department}</span>}
                          {stationLabel && <span className="badge">{stationLabel}</span>}
                          {entry.sessions > 0 && (
                            <span className="badge">{t("directory.activeSessions", { n: entry.sessions })}</span>
                          )}
                        </div>
                        <div className="directory-sub">
                          {personLabel && <span className="directory-user">{personLabel}</span>}
                          {personLabel && entry.os && <span>·</span>}
                          {entry.os && <span className="ellipsis">{entry.os}</span>}
                        </div>
                        <div className="directory-sub">
                          {ipText && <span className="directory-ip" title={entry.dnsName ? `${entry.dnsName} · ${ipText}` : ipText}>{ipText}</span>}
                          {ipText && <span>·</span>}
                          <span className="device-code">{fmtCode(codeStr)}</span>
                        </div>
                      </div>
                    </div>
                    <div className="directory-actions">
                      <button
                        type="button"
                        className={`icon-btn pin-btn ${pinned ? "pinned" : ""}`}
                        title={t(pinned ? "devices.unpin" : "devices.pin")}
                        aria-label={t(pinned ? "devices.unpin" : "devices.pin")}
                        onClick={() => store.toggleFavorite(codeStr)}
                      >
                        {pinned ? "★" : "☆"}
                      </button>
                      {primaryIp && (
                        <button
                          type="button"
                          className="icon-btn"
                          title={copiedKey === `ip:${codeStr}` ? t("common.copied") : t("directory.copyIp")}
                          aria-label={t("directory.copyIp")}
                          onClick={() => copyText(`ip:${codeStr}`, primaryIp)}
                        >
                          {copiedKey === `ip:${codeStr}` ? <IconCheck size={14} /> : <IconCopy size={14} />}
                        </button>
                      )}
                      <button
                        type="button"
                        className="primary-btn small"
                        disabled={off}
                        onClick={() => connectEntry(entry)}
                      >
                        {openSess ? t("devices.open") : t("directory.connect")}
                      </button>
                      <button
                        type="button"
                        className="icon-btn"
                        title={t("directory.terminal")}
                        aria-label={t("directory.terminal")}
                        disabled={connectDisabled}
                        onClick={() => terminalEntry(entry)}
                      >
                        <IconTerminal size={14} />
                      </button>
                    </div>
                  </div>
                );
              })}
            </div>
          )}
        </>
      )}
    </section>
  );
}

// ───────────────────────── 我的设备 ─────────────────────────

/** 超过这么多台时显示搜索框 */
const SEARCH_FROM = 7;

/** 我的设备：连接过的电脑，最近连过的在前面。点一下就连；可以重命名、移除（能撤销） */
function MyDevices() {
  const t = useT();
  const app = useStore((s) => s.app);
  const host = useStore((s) => s.host);
  const devices = useStore((s) => s.devices);
  const favorites = useStore((s) => s.favorites);
  const saved = useStore((s) => s.devicesSaved);
  const sessions = useStore((s) => s.sessions);
  const busy = useStore((s) => s.draft.busy);
  const preset = useStore((s) => s.draft.preset);
  const decoders = useStore((s) => s.decoders);
  const online = useStore((s) => s.server.state === "connected");
  const [query, setQuery] = useState("");
  const [editing, setEditing] = useState<string | null>(null);
  const [removed, setRemoved] = useState<SavedDevice | null>(null);

  // 撤销的机会只保留一会儿
  useEffect(() => {
    if (!removed) return;
    const timer = window.setTimeout(() => setRemoved(null), 6000);
    return () => clearTimeout(timer);
  }, [removed]);

  const visibleDevices = devices.filter((d) => !isSelfSavedDevice(d, host?.code, app?.hostname, app?.localIps));
  if (visibleDevices.length === 0 && !removed) {
    // 第一次用：告诉用户连过的电脑会出现在这里
    return saved ? (
      <section className="devices">
        <div className="section-head">
          <h2 className="section-title">{t("devices.title")}</h2>
        </div>
        <p className="devices-empty">{t("devices.empty")}</p>
      </section>
    ) : null;
  }
  // 桌面会话开着的显示"已打开"、点一下切过去；终端可以开好几个，不算
  const favSet = new Set(favorites);
  const open = new Map(sessions.filter(isDesktop).map((s) => [s.code, s]));
  const shown = visibleDevices
    .filter((d) => matchDevice(d, query))
    .sort((a, b) => Number(favSet.has(b.code)) - Number(favSet.has(a.code)));
  const disabled = busy || !online;
  /** 用上次的画质连（没记下画质的用主页上选的） */
  const openDevice = (d: SavedDevice) => {
    if (isSelfSavedDevice(d, host?.code, app?.hostname, app?.localIps)) return;
    void openSession(d.code, d.quality ?? presetSettings(preset, bestCodec(decoders)));
  };

  return (
    <section className="devices" aria-labelledby="devices-title">
      <div className="section-head">
        <h2 id="devices-title" className="section-title">
          {t("devices.title")}
          <span className="count">{visibleDevices.length}</span>
        </h2>
        {visibleDevices.length >= SEARCH_FROM ? (
          <label className="search">
            <IconSearch size={14} />
            <input
              value={query}
              placeholder={t("devices.search")}
              aria-label={t("devices.search")}
              onChange={(e) => setQuery(e.target.value)}
              onKeyDown={(e) => e.key === "Escape" && setQuery("")}
            />
          </label>
        ) : (
          <span className="section-hint">{t(saved ? "devices.hint" : "devices.hintWeb")}</span>
        )}
      </div>

      {removed && (
        <div className="undo-bar" role="status">
          <span>{t("devices.removed", { name: deviceTitle(removed) })}</span>
          <button
            className="text-btn"
            onClick={() => {
              restoreDevice(removed);
              setRemoved(null);
            }}
          >
            {t("devices.undo")}
          </button>
        </div>
      )}

      <div className="device-grid">
        {shown.map((d) => (
          <DeviceItem
            key={d.code}
            d={d}
            pinned={favSet.has(d.code)}
            session={open.get(d.code)}
            disabled={disabled}
            editing={editing === d.code}
            onTogglePin={() => store.toggleFavorite(d.code)}
            onOpen={() => openDevice(d)}
            onTerminal={() => void openTerminal(d.code)}
            onEdit={(on) => setEditing(on ? d.code : null)}
            onForget={() => {
              forgetDevice(d.code);
              setRemoved(d);
            }}
          />
        ))}
      </div>
      {shown.length === 0 && <p className="devices-empty">{t("devices.noMatch")}</p>}
    </section>
  );
}

function DeviceItem({
  d,
  pinned,
  session,
  disabled,
  editing,
  onTogglePin,
  onOpen,
  onTerminal,
  onEdit,
  onForget,
}: {
  d: SavedDevice;
  pinned: boolean;
  /** 已经打开的标签（点一下就切过去） */
  session: RemoteSession | undefined;
  disabled: boolean;
  editing: boolean;
  onTogglePin: () => void;
  onOpen: () => void;
  onTerminal: () => void;
  onEdit: (on: boolean) => void;
  onForget: () => void;
}) {
  const t = useT();
  useSession(session);
  const title = deviceTitle(d);
  // 打开着的可以随时切过去；其余的要等服务器连上、没有正在进行的连接
  const off = disabled && !session;
  const status = session
    ? session.state === "live"
      ? t("devices.open")
      : sessionStateText(session)
    : relativeTime(d.lastUsed, Date.now(), getLang() === "pt" ? "pt-BR" : "en");
  const p = d.quality ? matchPreset(d.quality) : null;
  const finish = (value: string | null) => {
    if (value !== null) renameDevice(d.code, value);
    onEdit(false);
  };

  return (
    <div
      role="button"
      tabIndex={0}
      className={`device-item ${session ? "open" : ""} ${off ? "disabled" : ""} ${editing ? "editing" : ""}`}
      title={[title !== d.name && d.name, d.os, fmtCode(d.code)].filter(Boolean).join(" · ")}
      aria-disabled={off}
      onClick={() => !off && !editing && onOpen()}
      onKeyDown={(e) => {
        if ((e.key === "Enter" || e.key === " ") && !off && !editing) {
          e.preventDefault();
          onOpen();
        }
      }}
    >
      <span className={`avatar ${session ? `on ${session.state}` : ""}`}>{title.slice(0, 1).toUpperCase()}</span>
      <span className="device-meta">
        {editing ? (
          <input
            className="device-rename"
            autoFocus
            defaultValue={title}
            maxLength={60}
            aria-label={t("devices.rename")}
            onClick={(e) => e.stopPropagation()}
            onFocus={(e) => e.target.select()}
            onKeyDown={(e) => {
              e.stopPropagation();
              if (e.key === "Enter") finish(e.currentTarget.value);
              else if (e.key === "Escape") finish(null);
            }}
            onBlur={(e) => finish(e.currentTarget.value)}
          />
        ) : (
          <span className="device-name">
            {pinned && <span className="fav-star" aria-hidden="true">★ </span>}
            {title}
          </span>
        )}
        <span className="device-sub">
          {session && <span className={`dot ${session.state}`} />}
          <span className="device-code">{fmtCode(d.code)}</span>
          {status && <span className="ellipsis">· {status}</span>}
          {!session && d.quality && <span className="ellipsis">· {p ? presetName(p) : t("connect.customQuality")}</span>}
        </span>
      </span>
      {!editing && (
        <span className="device-actions">
          <button
            className={`icon-btn pin-btn ${pinned ? "pinned" : ""}`}
            title={t(pinned ? "devices.unpin" : "devices.pin")}
            aria-label={t(pinned ? "devices.unpin" : "devices.pin")}
            onClick={(e) => {
              e.stopPropagation();
              onTogglePin();
            }}
          >
            {pinned ? "★" : "☆"}
          </button>
          <button
            className="icon-btn"
            title={t("devices.terminal")}
            aria-label={t("devices.terminal")}
            disabled={disabled}
            onClick={(e) => {
              e.stopPropagation();
              onTerminal();
            }}
          >
            <IconTerminal size={14} />
          </button>
          <button
            className="icon-btn"
            title={t("devices.rename")}
            aria-label={t("devices.rename")}
            onClick={(e) => {
              e.stopPropagation();
              onEdit(true);
            }}
          >
            <IconPencil size={13} />
          </button>
          <button
            className="icon-btn"
            title={t("devices.forget")}
            aria-label={t("devices.forget")}
            onClick={(e) => {
              e.stopPropagation();
              onForget();
            }}
          >
            <IconClose size={13} />
          </button>
        </span>
      )}
    </div>
  );
}
