// 设置：齿轮按钮打开，占满窗口（不是弹出层），左边是各部分，右边是内容。Esc 或"返回"回到原来的页面。
//
// * 通用：外观（跟随系统 / 浅色 / 深色）、语言、本机名称；
// * 本机（桌面版）：被控端的选项（开机自动启动、结束远程后锁屏、允许远程终端……）、控制码和配对码的更换、忘掉配对过的设备。
//   以前这些都在托盘菜单里；
// * 服务器：连接状态、地址和证书指纹（桌面版可以改）；
// * 更新（桌面版，有更新源的构建才有）；
// * 关于：版本、配置文件、快捷键、卸载（macOS）、退出 Airhand。
import { useEffect, useId, useState, type ReactNode } from "react";
import {
  api,
  toProblem,
  type HostState,
  type NetworkDiagnostics,
  type Problem,
  type ServerConfig,
  type UpdateChannel,
  type UpdateStatus,
} from "../lib/api";
import { hostAction } from "../lib/actions";
import { t, useT } from "../lib/i18n";
import { problemText, updateProblemText } from "../lib/messages";
import { OS } from "../lib/platform";
import { PRIVACY_POLICY } from "../lib/privacy-policy";
import { normalizeFingerprint, validServer } from "../lib/server-config";
import { serverStatus, store, useStore, type SettingsSection } from "../lib/store";
import { THEMES, setThemePref, useResolvedTheme, useThemePref, type ThemePref } from "../lib/theme";
import {
  IconArrowLeft,
  IconCheck,
  IconContrast,
  IconCopy,
  IconDownload,
  IconInfo,
  IconLogOut,
  IconMonitor,
  IconMoon,
  IconRefresh,
  IconServer,
  IconSettings,
  IconSun,
  IconTrash,
  IconWarn,
} from "./Icons";
import { BrandLogos } from "./BrandLogos";
import { fmtExternalId } from "./ExternalHomeView";
import { Logo } from "./Logo";

const SECTIONS: { id: SettingsSection; label: string; icon: typeof IconSettings }[] = [
  { id: "general", label: "settings.general", icon: IconSettings },
  { id: "host", label: "settings.host", icon: IconMonitor },
  { id: "server", label: "settings.server", icon: IconServer },
  { id: "updates", label: "settings.updates", icon: IconDownload },
  { id: "about", label: "settings.about", icon: IconInfo },
];

export function SettingsView() {
  const t = useT();
  const app = useStore((s) => s.app);
  const isExternal = app?.edition === "external";
  const current = useStore((s) => s.settingsSection);
  const host = useStore((s) => s.host);
  const update = useStore((s) => s.update);
  const hasHost = isExternal || (!!api.host && !!host?.available);
  const hasUpdates = !!api.updates && !!update?.enabled;
  const shown = SECTIONS.filter((s) => (s.id === "host" ? hasHost : s.id === "updates" ? hasUpdates : true));
  // 这一部分没有了（例如网页版没有本机）：显示第一部分
  const section = shown.some((s) => s.id === current) ? current : "general";

  // Esc 回到原来的页面（正在输入、弹出层或对话框开着时不算）
  useEffect(() => {
    const esc = (e: KeyboardEvent) => {
      if (e.key !== "Escape" || e.defaultPrevented) return;
      const el = document.activeElement;
      if (el instanceof HTMLInputElement || el instanceof HTMLTextAreaElement) return;
      if (document.querySelector("dialog[open], .popover")) return;
      store.closeSettings();
    };
    window.addEventListener("keydown", esc);
    return () => window.removeEventListener("keydown", esc);
  }, []);

  return (
    <div className="settings">
      <nav className="settings-nav" aria-label={t("settings.title")}>
        <button className="settings-back" onClick={store.closeSettings}>
          <IconArrowLeft size={16} />
          <span>{t("settings.back")}</span>
        </button>
        <div className="settings-nav-title">{t("settings.title")}</div>
        {shown.map((s) => (
          <button
            key={s.id}
            className={`nav-item ${section === s.id ? "active" : ""}`}
            aria-current={section === s.id ? "page" : undefined}
            onClick={() => store.setSettingsSection(s.id)}
          >
            <s.icon size={16} />
            <span>{t(s.label)}</span>
            {s.id === "updates" && update?.state === "available" && <span className="nav-dot" />}
          </button>
        ))}
      </nav>
      <div className="settings-body">
        <div className="settings-page" key={section}>
          {section === "general" && <GeneralPage />}
          {section === "host" && (isExternal ? <ExternalHostPage /> : host && <HostPage host={host} />)}
          {section === "server" && (isExternal ? <ExternalServerPage /> : <ServerPage />)}
          {section === "updates" && update && <UpdatesPage u={update} />}
          {section === "about" && <AboutPage />}
        </div>
      </div>
    </div>
  );
}

// ───────────────────────── 通用的小部件 ─────────────────────────

function Group({ title, children, foot }: { title?: string; children: ReactNode; foot?: ReactNode }) {
  return (
    <section className="group">
      {title && <h2 className="group-title">{title}</h2>}
      <div className="rows">{children}</div>
      {foot && <div className="group-foot">{foot}</div>}
    </section>
  );
}

function Row({ title, desc, children, stack }: { title: ReactNode; desc?: ReactNode; children?: ReactNode; stack?: boolean }) {
  return (
    <div className={`row ${stack ? "stack" : ""}`}>
      <div className="row-text">
        <div className="row-title">{title}</div>
        {desc && <div className="row-desc">{desc}</div>}
      </div>
      {children && <div className="row-control">{children}</div>}
    </div>
  );
}

/**
 * 一个开关。改了之后先显示新的值，等 Rust 那边改好了（状态跟着变）再以它为准；一直没变（没改成）就过一会儿退回去
 */
function ToggleRow({
  title,
  desc,
  checked,
  disabled,
  onChange,
  children,
}: {
  title: string;
  desc?: ReactNode;
  checked: boolean;
  disabled?: boolean;
  onChange: (on: boolean) => void;
  children?: ReactNode;
}) {
  const id = useId();
  const [pending, setPending] = useState<boolean | null>(null);
  useEffect(() => {
    if (pending !== null && checked === pending) setPending(null);
  }, [checked, pending]);
  useEffect(() => {
    if (pending === null) return;
    const timer = window.setTimeout(() => setPending(null), 5000);
    return () => clearTimeout(timer);
  }, [pending]);
  return (
    <div className={`row ${disabled ? "disabled" : ""}`}>
      <div className="row-text">
        <label className="row-title" htmlFor={id}>
          {title}
        </label>
        {desc && <div className="row-desc">{desc}</div>}
        {children}
      </div>
      <div className="row-control">
        <input
          id={id}
          type="checkbox"
          role="switch"
          className="switch"
          checked={pending ?? checked}
          disabled={disabled}
          onChange={(e) => {
            setPending(e.target.checked);
            onChange(e.target.checked);
          }}
        />
      </div>
    </div>
  );
}

/** 复制一段文字，复制好了显示一会儿"已复制" */
function CopyButton({ text }: { text: string }) {
  const t = useT();
  const [done, setDone] = useState(false);
  useEffect(() => {
    if (!done) return;
    const timer = window.setTimeout(() => setDone(false), 1500);
    return () => clearTimeout(timer);
  }, [done]);
  return (
    <button
      className={`ghost-btn small ${done ? "done" : ""}`}
      onClick={() =>
        void navigator.clipboard?.writeText(text).then(
          () => setDone(true),
          () => {},
        )
      }
    >
      {done ? <IconCheck size={14} /> : <IconCopy size={14} />}
      <span>{t(done ? "common.copied" : "common.copy")}</span>
    </button>
  );
}

// ───────────────────────── 通用 ─────────────────────────

function GeneralPage() {
  const t = useT();
  const app = useStore((s) => s.app);
  const externalPeersCount = useStore((s) => s.externalEngine?.savedPeers?.length ?? 0);
  const devicesCount = useStore((s) => s.devices.length) + externalPeersCount;
  const favCount = useStore((s) => s.favorites.length);
  const searchCount = useStore((s) => s.searchHistory.length);
  const captureSystemKeys = useStore((s) => s.captureSystemKeys);
  const web = api.kind === "web";
  const hasHistory = devicesCount + favCount + searchCount > 0;
  return (
    <>
      <h1 className="page-title">{t("settings.general")}</h1>
      <Group title={t("settings.appearance")}>
        <div className="row stack">
          <ThemePicker />
        </div>
      </Group>
      <Group title={t("settings.language")}>
        <Row title="Idioma / Language / 语言">
          <span>{t("pt")}</span>
        </Row>
      </Group>
      <Group title={t("shortcuts.settingsGroup")}>
        <ToggleRow
          title={t("shortcuts.captureWindows")}
          desc={t(web ? "shortcuts.captureHintWeb" : "shortcuts.captureHintDesktop")}
          checked={captureSystemKeys}
          onChange={(on) => store.setCaptureSystemKeys(on)}
        />
      </Group>
      <Group>
        <Row title={t("settings.name")} desc={t(web ? "settings.nameHintWeb" : "settings.nameHint")}>
          <span className="row-value" title={app?.hostname}>
            {app?.hostname || t("common.thisComputer")}
          </span>
        </Row>
      </Group>
      <Group title={t("history.title")}>
        <Row
          title={t("history.clear")}
          desc={
            <>
              {t("history.clearHint")}
              <span className="block">
                {hasHistory
                  ? t("history.summary", {
                      devices: devicesCount,
                      favorites: favCount,
                      searches: searchCount,
                    })
                  : t("history.empty")}
              </span>
            </>
          }
        >
          <button
            type="button"
            className="danger-ghost small"
            onClick={() => store.setConfirm({ kind: "clearHistory" })}
          >
            <IconTrash size={14} />
            <span>{t("history.clear")}</span>
          </button>
        </Row>
      </Group>
    </>
  );
}

const THEME_ICONS: Record<ThemePref, typeof IconSun> = { system: IconContrast, light: IconSun, dark: IconMoon };

/** 外观：三个选项，每个带一小块预览。跟随系统时写出系统现在是什么 */
function ThemePicker() {
  const t = useT();
  const pref = useThemePref();
  const resolved = useResolvedTheme();
  const choose = (p: ThemePref) => {
    setThemePref(p);
    void api.setTheme(p);
  };
  return (
    <div className="theme-picker">
      <div className="theme-options" role="radiogroup" aria-label={t("settings.appearance")}>
        {THEMES.map((p) => {
          const Icon = THEME_ICONS[p];
          return (
            <button
              key={p}
              role="radio"
              aria-checked={pref === p}
              className={`theme-option ${pref === p ? "active" : ""}`}
              onClick={() => choose(p)}
            >
              <span className={`theme-preview ${p}`} aria-hidden>
                <span className="tp-bar" />
                <span className="tp-card" />
                <span className="tp-card" />
              </span>
              <span className="theme-label">
                <Icon size={15} />
                {t(`theme.${p}`)}
              </span>
            </button>
          );
        })}
      </div>
      {pref === "system" && <div className="row-desc">{t(`theme.systemNow.${resolved}`)}</div>}
    </div>
  );
}

// ───────────────────────── 本机 ─────────────────────────

function HostPage({ host }: { host: HostState }) {
  const t = useT();
  const awdl = host.pauseAwdl;
  const autostart = host.autostart;
  const running = host.runtime === "running";
  const autostartTitle = OS === "win" && !host.userInstall ? t("autostart.service") : t("autostart.user");
  const autostartHint =
    autostart?.note === "notInstalled"
      ? t("autostart.notInstalled")
      : autostart?.note === "needsApproval"
        ? t("autostart.needsApproval")
        : OS === "mac"
          ? t("autostart.macHint")
          : t(host.userInstall ? "autostart.userHint" : "autostart.serviceHint");
  return (
    <>
      <h1 className="page-title">{t("settings.host")}</h1>
      {host.userInstall && (
        <div className="alert">
          <IconInfo size={16} />
          <span className="alert-text">{t("settings.userInstall")}</span>
        </div>
      )}

      {autostart && (
        <Group title={t("settings.startup")}>
          <ToggleRow
            title={autostartTitle}
            desc={autostartHint}
            checked={autostart.on}
            disabled={!autostart.enabled}
            onChange={(on) => hostAction({ cmd: "setAutostart", on })}
          />
        </Group>
      )}

      {(host.lockOnEnd !== null || host.remoteTerminal !== null || host.preventSleep !== null || awdl) && (
        <Group title={t("settings.remote")}>
          {host.lockOnEnd !== null && (
            <ToggleRow
              title={t("lockOnEnd.title")}
              desc={t("lockOnEnd.hint")}
              checked={host.lockOnEnd}
              onChange={(on) => hostAction({ cmd: "setLockOnEnd", on })}
            />
          )}
          {host.remoteTerminal !== null && (
            <ToggleRow
              title={t("remoteTerminal.title")}
              desc={t("remoteTerminal.hint")}
              checked={host.remoteTerminal}
              onChange={(on) => hostAction({ cmd: "setRemoteTerminal", on })}
            />
          )}
          {host.preventSleep !== null && (
            <ToggleRow
              title={t("preventSleep.title")}
              desc={t("preventSleep.hint")}
              checked={host.preventSleep}
              onChange={(on) => hostAction({ cmd: "setPreventSleep", on })}
            />
          )}
          {awdl && (
            <ToggleRow
              title={t("pauseAwdl.title")}
              desc={t("pauseAwdl.hint")}
              checked={awdl.on}
              disabled={awdl.busy}
              onChange={(on) => hostAction({ cmd: "setPauseAwdl", on })}
            >
              {awdl.busy ? (
                <div className="row-status">
                  <span className="spinner tiny" />
                  {t("pauseAwdl.busy")}
                </div>
              ) : awdl.problem ? (
                <div className="row-status warn">
                  <IconWarn size={14} />
                  {t(`pauseAwdl.${awdl.problem}`)}
                  <button className="text-btn" onClick={() => hostAction({ cmd: "repairAwdl" })}>
                    {t("pauseAwdl.repair")}
                  </button>
                </div>
              ) : (
                awdl.paused && <div className="row-status good">{t("pauseAwdl.paused")}</div>
              )}
            </ToggleRow>
          )}
        </Group>
      )}

      {running && (
        <Group title={t("settings.security")}>
          {host.allowConsent !== null && host.allowConsent !== undefined && api.setAllowConsent && (
            <ToggleRow
              title={t("host.allowConsent")}
              desc={t("host.allowConsentHint")}
              checked={host.allowConsent}
              onChange={(on) => void api.setAllowConsent?.(on)}
            />
          )}
          {api.setLocalUnattendedPassword && <LocalPasswordRow host={host} />}
          <DefaultConnectPasswordRow />
          {host.lanPort && (
            <Row title={t("lan.badge")} desc={t("lan.portLabel", { port: host.lanPort })}>
              <span className="status-pill good">
                <span className="dot" />
                UDP {host.lanPort}
              </span>
            </Row>
          )}
          <Row title={t("host.code")} desc={t("security.codeHint")}>
            {host.code && <span className="row-value mono">{`${host.code.slice(0, 3)} ${host.code.slice(3)}`}</span>}
            <button className="ghost-btn small" disabled={!host.code} onClick={() => store.setConfirm({ kind: "newCode" })}>
              <IconRefresh size={14} />
              {t("common.change")}
            </button>
          </Row>
          <Row title={t("host.pairing")} desc={t("security.pairingHint")}>
            {host.pairing && !host.pairingLocked && (
              <span className="row-value mono">{`${host.pairing.slice(0, 3)} ${host.pairing.slice(3)}`}</span>
            )}
            <button className="ghost-btn small" onClick={() => hostAction({ cmd: "newPairing" })}>
              <IconRefresh size={14} />
              {t("common.change")}
            </button>
          </Row>
          <Row
            title={t("security.paired")}
            desc={host.paired > 0 ? t("security.pairedCount", { n: host.paired }) : t("security.pairedNone")}
          >
            <button
              className="danger-ghost small"
              disabled={host.paired === 0}
              onClick={() => store.setConfirm({ kind: "forgetPaired", n: host.paired })}
            >
              {t("security.forget")}
            </button>
          </Row>
        </Group>
      )}

      {api.externalEngineStatus && <ExternalHostGroups includeDefaultConnect={false} />}
    </>
  );
}

function LocalPasswordRow({ host }: { host: HostState }) {
  const t = useT();
  const [pw, setPw] = useState("");
  const [confirm, setConfirm] = useState("");
  const [show, setShow] = useState(false);
  const [saved, setSaved] = useState(false);
  const [err, setErr] = useState<string | null>(null);

  const save = () => {
    const v = pw.trim();
    if (v.length < 6) {
      setErr(t("extEngine.passwordTooShort"));
      return;
    }
    if (v !== confirm.trim()) {
      setErr(t("extEngine.passwordMismatch"));
      return;
    }
    setErr(null);
    void api.setLocalUnattendedPassword?.(v).then(() => {
      setPw("");
      setConfirm("");
      setSaved(true);
      window.setTimeout(() => setSaved(false), 2200);
    });
  };

  return (
    <Row
      title={t("host.localPassword")}
      desc={
        <>
          {t("host.localPasswordHint")}
          {host.hasLocalPassword && (
            <span className="badge" style={{ marginLeft: 8 }}>
              {t("host.localPasswordConfigured")}
            </span>
          )}
        </>
      }
      stack
    >
      <div className="pw-register-form">
        <div className="local-pw-row">
          <input
            type={show ? "text" : "password"}
            className="text-input"
            value={pw}
            placeholder={t("host.localPasswordSet")}
            autoComplete="new-password"
            onChange={(e) => {
              setPw(e.target.value);
              setErr(null);
            }}
          />
          <input
            type={show ? "text" : "password"}
            className="text-input"
            value={confirm}
            placeholder={t("extEngine.confirmPasswordPlaceholder")}
            autoComplete="new-password"
            onChange={(e) => {
              setConfirm(e.target.value);
              setErr(null);
            }}
            onKeyDown={(e) => {
              if (e.key === "Enter") save();
            }}
          />
        </div>
        {err && <div className="field-error">{err}</div>}
        <div className="local-pw-row">
          <button type="button" className="ghost-btn small" onClick={() => setShow((s) => !s)}>
            {t(show ? "extEngine.hidePassword" : "extEngine.showPassword")}
          </button>
          <button type="button" className="primary-btn small" disabled={!pw.trim() || !confirm.trim()} onClick={save}>
            {saved ? <IconCheck size={14} /> : null}
            <span>{t("host.localPasswordSave")}</span>
          </button>
          {host.hasLocalPassword && (
            <button
              type="button"
              className="danger-ghost small"
              onClick={() => void api.setLocalUnattendedPassword?.(null)}
            >
              {t("host.localPasswordClear")}
            </button>
          )}
        </div>
      </div>
    </Row>
  );
}

/** Cadastro pós-instalação da senha padrão de conexão remota (salva criptografada via Windows DPAPI). */
function DefaultConnectPasswordRow() {
  const t = useT();
  const savedPw = useStore((s) => s.unattendedPassword);
  const remember = useStore((s) => s.rememberUnattended);
  const [draft, setDraft] = useState("");
  const [show, setShow] = useState(false);
  const [done, setDone] = useState(false);

  const hasSaved = remember && savedPw.trim().length > 0;

  const save = () => {
    const v = draft.trim();
    if (!v) return;
    store.setRememberUnattended(true);
    store.setUnattendedPassword(v);
    setDraft("");
    setDone(true);
    window.setTimeout(() => setDone(false), 2200);
  };

  return (
    <Row
      title={t("extEngine.defaultConnectPasswordTitle")}
      desc={
        <>
          {t("extEngine.defaultConnectPasswordHint")}
          {hasSaved && (
            <span className="badge" style={{ marginLeft: 8 }}>
              {t("host.localPasswordConfigured")}
            </span>
          )}
        </>
      }
      stack
    >
      <div className="local-pw-row">
        <input
          type={show ? "text" : "password"}
          className="text-input"
          value={draft}
          placeholder={t("extEngine.defaultConnectPasswordPlaceholder")}
          autoComplete="new-password"
          onChange={(e) => setDraft(e.target.value)}
          onKeyDown={(e) => {
            if (e.key === "Enter") save();
          }}
        />
        <button type="button" className="ghost-btn small" onClick={() => setShow((s) => !s)}>
          {t(show ? "extEngine.hidePassword" : "extEngine.showPassword")}
        </button>
        <button type="button" className="primary-btn small" disabled={!draft.trim()} onClick={save}>
          {done ? <IconCheck size={14} /> : null}
          <span>{t("host.localPasswordSave")}</span>
        </button>
        {hasSaved && (
          <button type="button" className="danger-ghost small" onClick={() => store.clearUnattendedPassword()}>
            {t("host.localPasswordClear")}
          </button>
        )}
      </div>
    </Row>
  );
}

/** Página "Este dispositivo" dedicada ao iRemote Externo: serviço Windows + cadastro pós-instalação da senha de acesso remoto. */
function ExternalHostPage() {
  const t = useT();
  return (
    <>
      <h1 className="page-title">{t("settings.host")}</h1>
      <ExternalHostGroups includeDefaultConnect />
    </>
  );
}

/** Grupos de configuração do motor externo (usados tanto no iRemote Híbrido quanto no iRemote Externo). */
function ExternalHostGroups({ includeDefaultConnect }: { includeDefaultConnect: boolean }) {
  const t = useT();
  const engine = useStore((s) => s.externalEngine);
  const [pw, setPw] = useState("");
  const [confirm, setConfirm] = useState("");
  const [show, setShow] = useState(false);
  const [verification, setVerification] = useState(engine?.verificationMethod || "use-both-passwords");
  const [approveMode, setApproveMode] = useState(engine?.approveMode || "both");
  const [busy, setBusy] = useState(false);
  const [svcBusy, setSvcBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [savedMsg, setSavedMsg] = useState<string | null>(null);

  useEffect(() => {
    if (!engine && api.externalEngineStatus) {
      void api.externalEngineStatus().then(store.setExternalEngine).catch(() => {});
    }
  }, []);

  useEffect(() => {
    if (engine) {
      setVerification(engine.verificationMethod || "use-both-passwords");
      setApproveMode(engine.approveMode || "both");
    }
  }, [engine?.verificationMethod, engine?.approveMode]);

  const applyPassword = async (clear: boolean) => {
    if (!api.externalSetRemotePassword) return;
    setError(null);
    setSavedMsg(null);
    let targetPw: string | null = null;
    if (!clear) {
      const v = pw.trim();
      if (v.length < 6) {
        setError(t("extEngine.passwordTooShort"));
        return;
      }
      if (v !== confirm.trim()) {
        setError(t("extEngine.passwordMismatch"));
        return;
      }
      targetPw = v;
    }
    setBusy(true);
    try {
      const next = await api.externalSetRemotePassword(targetPw, verification, approveMode);
      store.setExternalEngine(next);
      setPw("");
      setConfirm("");
      setSavedMsg(t(clear ? "extEngine.passwordClearedMsg" : "extEngine.passwordSavedMsg"));
      window.setTimeout(() => setSavedMsg(null), 3500);
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    } finally {
      setBusy(false);
    }
  };

  const runService = async (action: "install" | "start" | "stop") => {
    if (!api.externalControlService) return;
    setSvcBusy(true);
    setError(null);
    try {
      const next = await api.externalControlService(action);
      store.setExternalEngine(next);
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    } finally {
      setSvcBusy(false);
    }
  };

  return (
    <>
      <Group title={t("extEngine.serviceGroupTitle")}>
        <Row title={t("extEngine.idLabel")} desc={engine?.lastError || t("extEngine.idSettingsHint")}>
          {engine?.deviceId ? (
            <>
              <span className="row-value mono">{fmtExternalId(engine.deviceId)}</span>
              <CopyButton text={engine.deviceId} />
            </>
          ) : (
            <span className="status-pill muted">{t("extEngine.statusWaitingId")}</span>
          )}
          {api.externalRegenerateId && engine?.available && (
            <button
              type="button"
              className="ghost-btn small"
              disabled={svcBusy}
              onClick={async () => {
                setSvcBusy(true);
                setError(null);
                setSavedMsg(null);
                try {
                  const next = await api.externalRegenerateId?.();
                  if (next) {
                    store.setExternalEngine(next);
                    if (next.deviceId) {
                      setSavedMsg(t("extEngine.idRegenerated", { id: fmtExternalId(next.deviceId) }));
                      window.setTimeout(() => setSavedMsg(null), 4000);
                    }
                  }
                } catch (e) {
                  setError(e instanceof Error ? e.message : String(e));
                } finally {
                  setSvcBusy(false);
                }
              }}
            >
              <IconRefresh size={13} className={svcBusy ? "spin" : undefined} />
              <span>{t("extEngine.regenerateIdShort")}</span>
            </button>
          )}
        </Row>
        <Row
          title={t("extEngine.serviceTitle")}
          desc={t(engine?.serviceRunning ? "extEngine.serviceRunningDesc" : "extEngine.serviceStoppedDesc")}
        >
          <span className={`status-pill ${engine?.serviceRunning ? "good" : "warn"}`}>
            <span className="dot" />
            {t(engine?.serviceRunning ? "extEngine.serviceRunning" : "extEngine.serviceStopped")}
          </span>
          {engine?.serviceRunning ? (
            <button
              type="button"
              className="ghost-btn small"
              disabled={svcBusy}
              onClick={() => void runService("stop")}
            >
              {t("extEngine.serviceStop")}
            </button>
          ) : (
            <button
              type="button"
              className="primary-btn small"
              disabled={svcBusy || !engine?.available}
              onClick={() => void runService(engine?.serviceInstalled ? "start" : "install")}
            >
              {svcBusy ? <span className="spinner tiny" /> : null}
              <span>{t(engine?.serviceInstalled ? "extEngine.serviceStart" : "extEngine.serviceInstall")}</span>
            </button>
          )}
        </Row>
      </Group>

      <Group title={t("extEngine.postInstallPasswordGroup")}>
        <Row
          title={t("extEngine.remotePasswordTitle")}
          desc={
            <>
              {t("extEngine.postInstallPasswordDesc")}
              {engine?.hasPermanentPassword && (
                <span className="badge" style={{ marginLeft: 8 }}>
                  {t("host.localPasswordConfigured")}
                </span>
              )}
            </>
          }
          stack
        >
          <div className="pw-register-form">
            <div className="local-pw-row">
              <input
                type={show ? "text" : "password"}
                className="text-input"
                value={pw}
                placeholder={t("extEngine.newPasswordPlaceholder")}
                autoComplete="new-password"
                disabled={busy}
                onChange={(e) => {
                  setPw(e.target.value);
                  setError(null);
                }}
              />
              <input
                type={show ? "text" : "password"}
                className="text-input"
                value={confirm}
                placeholder={t("extEngine.confirmPasswordPlaceholder")}
                autoComplete="new-password"
                disabled={busy}
                onChange={(e) => {
                  setConfirm(e.target.value);
                  setError(null);
                }}
                onKeyDown={(e) => {
                  if (e.key === "Enter") void applyPassword(false);
                }}
              />
            </div>

            <div className="ext-select-grid">
              <label className="field">
                <span className="field-label">{t("extEngine.verificationLabel")}</span>
                <select
                  className="text-input"
                  value={verification}
                  disabled={busy}
                  onChange={(e) => setVerification(e.target.value)}
                >
                  <option value="use-both-passwords">{t("extEngine.verifBoth")}</option>
                  <option value="use-permanent-password">{t("extEngine.verifPermanentOnly")}</option>
                  <option value="use-temporary-password">{t("extEngine.verifTempOnly")}</option>
                </select>
              </label>
              <label className="field">
                <span className="field-label">{t("extEngine.approveModeLabel")}</span>
                <select
                  className="text-input"
                  value={approveMode}
                  disabled={busy}
                  onChange={(e) => setApproveMode(e.target.value)}
                >
                  <option value="both">{t("extEngine.approveBoth")}</option>
                  <option value="password">{t("extEngine.approvePasswordOnly")}</option>
                  <option value="click">{t("extEngine.approveClickOnly")}</option>
                </select>
              </label>
            </div>

            {error && (
              <div className="alert bad" role="alert">
                <IconWarn size={15} />
                <span className="alert-text">{error}</span>
              </div>
            )}
            {savedMsg && (
              <div className="alert" role="status">
                <IconCheck size={15} />
                <span className="alert-text">{savedMsg}</span>
              </div>
            )}

            <div className="local-pw-row">
              <button type="button" className="ghost-btn small" disabled={busy} onClick={() => setShow((s) => !s)}>
                {t(show ? "extEngine.hidePassword" : "extEngine.showPassword")}
              </button>
              <button
                type="button"
                className="primary-btn small"
                disabled={busy || !pw.trim() || !confirm.trim()}
                onClick={() => void applyPassword(false)}
              >
                {busy ? <span className="spinner tiny" /> : null}
                <span>{t("extEngine.saveRemotePassword")}</span>
              </button>
              {engine?.hasPermanentPassword && (
                <button
                  type="button"
                  className="danger-ghost small"
                  disabled={busy}
                  onClick={() => void applyPassword(true)}
                >
                  {t("host.localPasswordClear")}
                </button>
              )}
            </div>
          </div>
        </Row>

        {includeDefaultConnect && <DefaultConnectPasswordRow />}
      </Group>
    </>
  );
}

/** Página "Servidor" dedicada ao iRemote Externo (Rede Pública P2P por padrão, servidor próprio opcional). */
function ExternalServerPage() {
  const t = useT();
  return (
    <>
      <h1 className="page-title">{t("settings.server")}</h1>
      <ExternalServerGroup />
    </>
  );
}

/** Grupo de configuração da rede externa P2P (usado tanto no iRemote Híbrido quanto no iRemote Externo). */
function ExternalServerGroup() {
  const t = useT();
  const engine = useStore((s) => s.externalEngine);
  const [server, setServer] = useState(engine?.relayServer ?? "");
  const [key, setKey] = useState(engine?.relayKey ?? "");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [saved, setSaved] = useState(false);

  useEffect(() => {
    if (engine) {
      setServer(engine.relayServer ?? "");
      setKey(engine.relayKey ?? "");
    }
  }, [engine?.relayServer, engine?.relayKey]);

  const apply = async (nextServer: string, nextKey: string) => {
    if (!api.externalSetRelayServer) return;
    setBusy(true);
    setError(null);
    setSaved(false);
    try {
      const updated = await api.externalSetRelayServer(nextServer, nextKey);
      store.setExternalEngine(updated);
      setSaved(true);
      window.setTimeout(() => setSaved(false), 2500);
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    } finally {
      setBusy(false);
    }
  };

  return (
    <Group title={t("extEngine.networkTitle")} foot={t("extEngine.networkFoot")}>
        <Row
          title={engine?.relayServer ? t("extEngine.statusCustomServer") : t("extEngine.statusP2P")}
          desc={engine?.relayServer ? engine.relayServer : t("extEngine.publicNetworkDesc")}
        >
          <span className="status-pill good">
            <span className="dot" />
            {engine?.relayServer ? "Custom" : "P2P"}
          </span>
        </Row>
        <div className="row stack">
          <div className="form">
            <div className="field">
              <label className="field-label">{t("extEngine.customServerLabel")}</label>
              <input
                className="text-input mono"
                value={server}
                placeholder={t("extEngine.customServerPlaceholder")}
                disabled={busy}
                onChange={(e) => setServer(e.target.value)}
              />
            </div>
            <div className="field">
              <label className="field-label">{t("extEngine.customKeyLabel")}</label>
              <input
                className="text-input mono"
                value={key}
                placeholder={t("extEngine.customKeyPlaceholder")}
                disabled={busy}
                onChange={(e) => setKey(e.target.value)}
              />
            </div>
            {error && (
              <div className="alert bad" role="alert">
                <IconWarn size={15} />
                <span className="alert-text">{error}</span>
              </div>
            )}
            <div className="local-pw-row">
              <button
                type="button"
                className="primary-btn small"
                disabled={busy}
                onClick={() => void apply(server.trim(), key.trim())}
              >
                {saved ? <IconCheck size={14} /> : null}
                <span>{t("host.localPasswordSave")}</span>
              </button>
              {(server.trim() || key.trim() || engine?.relayServer) && (
                <button
                  type="button"
                  className="ghost-btn small"
                  disabled={busy}
                  onClick={() => {
                    setServer("");
                    setKey("");
                    void apply("", "");
                  }}
                >
                  {t("extEngine.resetPublicP2P")}
                </button>
              )}
            </div>
          </div>
        </div>
      </Group>
  );
}

// ───────────────────────── 服务器 ─────────────────────────

function ServerPage() {
  const t = useT();
  const status = useStore(serverStatus);
  const server = useStore((s) => s.server);
  const problem = useStore((s) => s.serverProblem);
  const switching = useStore((s) => s.switchingServer);
  const app = useStore((s) => s.app);
  const [editing, setEditing] = useState(false);
  // 刚换了服务器设置、和控制端服务断开的那一下也写"正在连接"
  const state = switching && server.state === "disconnected" ? "connecting" : server.state;
  const tone = status === "connected" ? "good" : status === "connecting" ? "warn" : "bad";
  return (
    <>
      <h1 className="page-title">{t("settings.server")}</h1>
      <Group
        title={t("server.title")}
        foot={
          <>
            {t("server.hint")}
            {api.kind === "web" && <span className="block">{t("server.webHint")}</span>}
          </>
        }
      >
        <Row
          title={t(`server.${state}`)}
          desc={
            problem && status !== "connected" ? (
              <>
                {problemText(problem)}
                <span className="block">{t(server.state === "connecting" ? "server.retrying" : "server.retryLater")}</span>
              </>
            ) : undefined
          }
        >
          <span className={`status-pill ${tone} ${server.state === "connecting" ? "trying" : ""}`}>
            <span className="dot" />
            {t(`server.short.${status}`)}
          </span>
        </Row>
        {app &&
          (editing && api.serverSettings ? (
            <div className="row stack">
              <ServerForm
                onCancel={() => setEditing(false)}
                onSaved={(cfg, changed) => {
                  setEditing(false);
                  if (changed) store.serverSwitched();
                  store.setApp({ ...app, server: cfg.server, pinned: cfg.fingerprint !== "" });
                }}
              />
            </div>
          ) : (
            <Row
              title={t("server.address")}
              desc={
                <>
                  <span className="mono">{app.server}</span>
                  {!app.pinned && (
                    <span className="badge warn" title={t("server.unpinnedHint")}>
                      {t("server.unpinned")}
                    </span>
                  )}
                </>
              }
            >
              {api.serverSettings && (
                <button className="ghost-btn small" onClick={() => setEditing(true)}>
                  {t("server.edit")}
                </button>
              )}
            </Row>
          ))}
      </Group>
      {api.diagnoseNetwork && <NetworkDiagGroup />}
      {api.externalEngineStatus && <ExternalServerGroup />}
    </>
  );
}

function NetworkDiagGroup() {
  const t = useT();
  const [busy, setBusy] = useState(false);
  const [result, setResult] = useState<NetworkDiagnostics | null>(null);

  const run = async () => {
    setBusy(true);
    try {
      const r = await api.diagnoseNetwork?.();
      if (r) setResult(r);
    } finally {
      setBusy(false);
    }
  };

  return (
    <Group title={t("diag.title")}>
      <Row title={t("diag.title")} desc={result ? undefined : t("lan.scan")}>
        <button type="button" className="ghost-btn small" disabled={busy} onClick={() => void run()}>
          <IconRefresh size={14} className={busy ? "spin" : undefined} />
          <span>{t(busy ? "diag.running" : "diag.run")}</span>
        </button>
      </Row>
      {result && (
        <div className="row stack diag-results">
          <div className={`diag-line ${result.relayReachable ? "good" : "bad"}`}>
            <span className="dot" />
            <span>
              {result.relayReachable
                ? t("diag.relayOk", {
                    addr: result.relayResolved ?? result.server,
                    ms: result.relayRttMs ?? 0,
                  })
                : t("diag.relayFail", { server: result.server })}
            </span>
          </div>
          <div className="diag-line good">
            <span className="dot" />
            <span>
              {t("diag.lanPeers", {
                n: result.lanPeersFound,
                port: result.lanDirectPort ?? result.lanDiscoveryPort,
              })}
            </span>
          </div>
          {result.localIps.length > 0 && (
            <div className="row-desc mono">{t("diag.localIps", { ips: result.localIps.join(", ") })}</div>
          )}
        </div>
      )}
    </Group>
  );
}

/**
 * 改服务器地址和证书指纹（桌面版）。规则和 Rust 的一样（见 server-config.ts），填得不对时就在输入框下面说明、不让保存。
 * 保存后 Rust 写进 config.toml，本机的被控端和主窗口马上换过去；`changed`：设置变了（和控制端服务的连接会断开一下）
 */
function ServerForm({ onCancel, onSaved }: { onCancel: () => void; onSaved: (cfg: ServerConfig, changed: boolean) => void }) {
  const t = useT();
  const settings = api.serverSettings!;
  const [cfg, setCfg] = useState<ServerConfig | null>(null);
  const [address, setAddress] = useState("");
  const [fingerprint, setFingerprint] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<Problem | null>(null);
  const addressId = useId();
  const fpId = useId();

  useEffect(() => {
    let live = true;
    settings.get().then(
      (c) => {
        if (!live) return;
        setCfg(c);
        setAddress(c.server);
        setFingerprint(c.fingerprint);
      },
      (e) => live && setError(toProblem(e)),
    );
    return () => {
      live = false;
    };
  }, [settings]);

  if (!cfg) {
    return error ? (
      <div className="alert bad" role="alert">
        <IconWarn size={16} />
        <span className="alert-text">{problemText(error)}</span>
      </div>
    ) : (
      <div className="loading">
        <span className="spinner tiny" />
      </div>
    );
  }

  const addressOk = validServer(address);
  const fp = normalizeFingerprint(fingerprint);
  const changed = address.trim() !== cfg.server || fp !== cfg.fingerprint;
  const isDefault = address.trim() === cfg.defaultServer && fp === cfg.defaultFingerprint;
  // 没有固定指纹、还是这个服务器时，给看第一次连接时记住的证书（可以和服务器日志对一下，一键固定）
  const remembered = !fp && address.trim() === cfg.server ? cfg.remembered : null;
  const canSave = addressOk && fp !== null && changed && !busy;

  const save = async () => {
    if (!canSave || fp === null) return;
    setBusy(true);
    setError(null);
    try {
      const next = await settings.set(address.trim(), fp);
      onSaved(next, next.server !== cfg.server || next.fingerprint !== cfg.fingerprint);
    } catch (e) {
      setError(toProblem(e));
      setBusy(false);
    }
  };

  return (
    <form
      className="form"
      onSubmit={(e) => {
        e.preventDefault();
        void save();
      }}
    >
      <div className="field">
        <label className="field-label" htmlFor={addressId}>
          {t("server.address")}
        </label>
        <input
          id={addressId}
          className={`text-input mono ${address.trim() && !addressOk ? "invalid" : ""}`}
          value={address}
          placeholder={cfg.defaultServer}
          spellCheck={false}
          autoComplete="off"
          autoCapitalize="off"
          autoFocus
          disabled={busy}
          onChange={(e) => setAddress(e.target.value)}
        />
        {address.trim() && !addressOk && <div className="field-error">{t("server.invalidAddress")}</div>}
      </div>

      <div className="field">
        <label className="field-label" htmlFor={fpId}>
          <span>
            {t("server.fingerprint")} <span className="field-optional">{t("server.optional")}</span>
          </span>
        </label>
        <textarea
          id={fpId}
          className={`text-input mono ${fp === null ? "invalid" : ""}`}
          rows={2}
          value={fingerprint}
          placeholder={t("server.fingerprintPlaceholder")}
          spellCheck={false}
          autoComplete="off"
          autoCapitalize="off"
          disabled={busy}
          onChange={(e) => setFingerprint(e.target.value)}
          // 指纹里没有换行：回车和地址栏一样是保存
          onKeyDown={(e) => {
            if (e.key === "Enter" && !e.shiftKey && !e.nativeEvent.isComposing) {
              e.preventDefault();
              void save();
            }
          }}
        />
        {fp === null ? (
          <div className="field-error">{t("server.invalidFingerprint")}</div>
        ) : (
          <div className="field-hint">{t(fp ? "server.pinnedHint" : "server.unpinnedEditHint")}</div>
        )}
        {remembered && (
          <div className="remembered">
            <div className="remembered-head">
              <span>{t("server.remembered")}</span>
              <button type="button" className="text-btn" disabled={busy} onClick={() => setFingerprint(remembered)}>
                {t("server.pinRemembered")}
              </button>
            </div>
            <div className="mono">{remembered}</div>
          </div>
        )}
      </div>

      <div className="field-hint">{t("server.applyHint")}</div>

      {error && (
        <div className="alert bad" role="alert">
          <IconWarn size={16} />
          <span className="alert-text">{problemText(error)}</span>
        </div>
      )}

      <div className="form-actions">
        {!isDefault && (
          <button
            type="button"
            className="text-btn"
            title={t("server.useDefaultHint")}
            disabled={busy}
            onClick={() => {
              setAddress(cfg.defaultServer);
              setFingerprint(cfg.defaultFingerprint);
            }}
          >
            {t("server.useDefault")}
          </button>
        )}
        <span className="spacer" />
        <button type="button" className="ghost-btn" disabled={busy} onClick={onCancel}>
          {t("confirm.cancel")}
        </button>
        <button type="submit" className="primary-btn" disabled={!canSave}>
          {busy && <span className="spinner tiny" />}
          {t("server.save")}
        </button>
      </div>
    </form>
  );
}

// ───────────────────────── 更新 ─────────────────────────

const CHANNELS: UpdateChannel[] = ["stable", "prerelease"];

/**
 * 自动更新（桌面版，有更新源的构建才有）：现在怎么样、一个按钮（检查 / 更新 / 重试）、更新通道、自动检查。
 * 检查、下载、安装都在 Rust 里，这里只显示和转达
 */
function UpdatesPage({ u }: { u: UpdateStatus }) {
  const t = useT();
  const updates = api.updates!;
  const release = "release" in u ? u.release : null;
  const pct = u.state === "downloading" && u.total > 0 ? Math.min(100, Math.floor((u.received * 100) / u.total)) : 0;
  const showRestartHint = u.canInstall && (u.state === "available" || (u.state === "failed" && release));
  return (
    <>
      <h1 className="page-title">{t("settings.updates")}</h1>
      <Group>
        <div className="row stack">
          <div className="update-head">
            <div className="row-text">
              <div className={`update-state ${u.state}`} role={u.state === "failed" ? "alert" : undefined}>
                {updateStateText(u)}
                {release?.prerelease && <span className="badge warn">{t("update.prereleaseBadge")}</span>}
              </div>
              <div className="row-desc">{t("about.desktop", { version: u.current })}</div>
            </div>
            <UpdateButton u={u} />
          </div>
          {u.state === "downloading" && (
            <div className="progress" role="progressbar" aria-valuenow={pct} aria-valuemin={0} aria-valuemax={100}>
              <div style={{ width: `${pct}%` }} />
            </div>
          )}
          {release && release.notes && (
            <div className="update-notes">
              <div className="update-notes-title">{t("update.whatsNew")}</div>
              <pre className="update-notes-body">{release.notes}</pre>
            </div>
          )}
          {release && (
            <button className="text-btn left" onClick={() => void updates.openPage()}>
              {t("update.notes")}
            </button>
          )}
          {showRestartHint && <div className="row-desc">{t("update.restartHint")}</div>}
          {!u.canInstall && release && <div className="row-desc">{t("update.manualHint")}</div>}
        </div>
      </Group>
      <Group title={t("update.channel")} foot={t(`update.channelHint.${u.channel}` as const)}>
        <Row title={t("update.channel")}>
          <div className="segmented" role="group" aria-label={t("update.channel")}>
            {CHANNELS.map((c) => {
              const release = "release" in u ? u.release : null;
              const version = release?.version ?? "";
              return (
                <button
                  key={c}
                  className={u.channel === c ? "active" : ""}
                  aria-pressed={u.channel === c}
                  onClick={() => void updates.setChannel(c)}
                >
                  {t(`update.channel.${c}` as const)} {version && `v${version}`}
                </button>
              );
            })}
          </div>
        </Row>
        <ToggleRow
          title={t("update.auto")}
          desc={t("update.autoHint")}
          checked={u.autoCheck}
          onChange={(on) => void updates.setAutoCheck(on)}
        />
      </Group>
    </>
  );
}

/** 更新现在怎么样了 */
function updateStateText(u: UpdateStatus): string {
  switch (u.state) {
    case "idle":
      return t("update.idle");
    case "checking":
      return t("update.checking");
    case "upToDate":
      return t("update.upToDate");
    case "available":
      return t("update.available", { version: u.release.version });
    case "downloading": {
      const pct = u.total > 0 ? Math.min(100, Math.floor((u.received * 100) / u.total)) : 0;
      return t("update.downloading", { version: u.release.version, pct });
    }
    case "installing":
      return t("update.installing", { version: u.release.version });
    case "failed": {
      const reason = updateProblemText(u.problem);
      return u.release
        ? t("update.failedInstall", { version: u.release.version, reason })
        : t("update.failedCheck", { reason });
    }
  }
}

/** 找到了新版本是"更新"（不能自己装时是"去下载"），没能更新是"重试"，其它时候是"检查更新" */
function UpdateButton({ u }: { u: UpdateStatus }) {
  const t = useT();
  const updates = api.updates;
  if (!updates || u.state === "downloading" || u.state === "installing") return null;
  const release = "release" in u ? u.release : null;
  const manual = !u.canInstall || (u.state === "failed" && u.problem.kind === "noPermission");
  if (release) {
    const label = manual ? t("update.download") : t(u.state === "failed" ? "update.retry" : "update.install");
    return (
      <button className="primary-btn" onClick={() => void updates.install()}>
        <IconDownload size={15} />
        {label}
      </button>
    );
  }
  return (
    <button className="ghost-btn" disabled={u.state === "checking"} onClick={() => void updates.check()}>
      <IconRefresh size={14} className={u.state === "checking" ? "spin" : undefined} />
      <span>{t("update.check")}</span>
    </button>
  );
}

// ───────────────────────── 关于 ─────────────────────────

function AboutPage() {
  const t = useT();
  const app = useStore((s) => s.app);
  const host = useStore((s) => s.host);
  const web = api.kind === "web";
  return (
    <>
      <h1 className="page-title">{t("settings.about")}</h1>
      <div className="about-head">
        <Logo size={52} />
        <div>
          <div className="about-name">{t("app.title")}</div>
          <div className="row-desc">{t("about.tagline")}</div>
          <div className="row-desc">{t("about.developer")}</div>
          <div className="row-desc">{t(web ? "about.web" : "about.desktop", { version: app?.version ?? "—" })}</div>
        </div>
      </div>
      <div style={{ marginBottom: 16 }}>
        <BrandLogos />
      </div>

      {/* Política de Privacidade / LGPD para a equipe de TI do HRMJ sob a ISMS */}
      <Group title={t("privacy.title")} foot={t("privacy.updated")}>
        <div className="row">
          <div className="row-text">
            <div className="row-desc">{t("privacy.summary")}</div>
          </div>
        </div>
        <details className="privacy-details">
          <summary>{t("privacy.open")}</summary>
          <div className="privacy-body">{PRIVACY_POLICY}</div>
        </details>
      </Group>

      {web && app?.authUser && (
        <Group title={app.authUser}>
          <div className="row">
            <div className="row-text">
              <div className="row-label">{t("about.webLogout")}</div>
            </div>
            <div className="row-control">
              <button
                type="button"
                className="ghost-btn"
                onClick={() => {
                  void fetch("/logout", { method: "POST" }).finally(() => window.location.reload());
                }}
              >
                {t("about.webLogout")}
              </button>
            </div>
          </div>
        </Group>
      )}

      {/* 设置、本机的控制码、我的设备都在这个文件里 */}
      {app?.configPath && (
        <Group title={t("menu.config")} foot={t("menu.configHint")}>
          <div className="row">
            <div className="row-text">
              <div className="path">{breakablePath(app.configPath)}</div>
            </div>
            <div className="row-control">
              <CopyButton text={app.configPath} />
            </div>
          </div>
        </Group>
      )}

      {/* Atalhos de projeção remota (Windows / AnyDesk / RDP) */}
      <Group title={t("shortcuts.aboutRemoteTitle")} foot={t("shortcuts.aboutRemoteHint")}>
        <div className="row">
          <div className="keys-grid">
            <Keys keys={["Win", "…"]}>{t("shortcuts.aboutWinKeys")}</Keys>
            <Keys keys={["Alt", "Tab"]}>{t("combo.altTab")}</Keys>
            <Keys keys={["Alt", "F4"]}>{t("combo.altF4")}</Keys>
            <Keys keys={["Ctrl", "Shift", "Esc"]}>{t("combo.taskManager")}</Keys>
            <Keys keys={["Ctrl", "Alt", "End"]}>{t("combo.ctrlAltDel")}</Keys>
            <Keys keys={["Ctrl", "Alt", "Home"]}>{t("shortcuts.aboutEscapeGrab")}</Keys>
          </div>
        </div>
      </Group>

      {/* 网页版：浏览器会拦下这些快捷键 */}
      {!web && (
        <Group title={t("menu.shortcuts")} foot={t("menu.shortcutsHint")}>
          <div className="row">
            <div className="keys-grid">
              <Keys keys={["Ctrl", "T"]}>{t("shortcut.newTab")}</Keys>
              <Keys keys={["Ctrl", "W"]}>{t("shortcut.closeTab")}</Keys>
              <Keys keys={["Ctrl", "Tab"]}>{t("shortcut.nextTab")}</Keys>
              <Keys keys={["Ctrl", "1~9"]}>{t("shortcut.nthTab")}</Keys>
              <Keys keys={["Ctrl", "Shift", "T"]}>{t("shortcut.reopen")}</Keys>
              <Keys keys={["Ctrl", ","]}>{t("shortcut.settings")}</Keys>
            </div>
          </div>
        </Group>
      )}

      {!web && api.host && (
        <Group>
          {host?.canUninstall && (
            <Row
              title={
                <span className="row-title-icon">
                  <IconTrash size={15} />
                  {t("about.uninstall")}
                </span>
              }
              desc={t("about.uninstallHint")}
            >
              <button className="ghost-btn small" onClick={() => hostAction({ cmd: "uninstall" })}>
                {t("about.uninstall")}
              </button>
            </Row>
          )}
          <Row
            title={
              <span className="row-title-icon">
                <IconLogOut size={15} />
                {t("about.quit")}
              </span>
            }
            desc={t("about.quitHint")}
          >
            <button className="danger-ghost small" onClick={() => store.setConfirm({ kind: "quit" })}>
              {t("about.quit")}
            </button>
          </Row>
        </Group>
      )}
    </>
  );
}

/** 长路径只在分隔符后面换行，不把文件名从中间断开 */
function breakablePath(path: string): ReactNode[] {
  return path.split(/(?<=[\\/])/).map((part, i) => (
    <span key={i}>
      {part}
      <wbr />
    </span>
  ));
}

function Keys({ keys, children }: { keys: string[]; children: ReactNode }) {
  return (
    <>
      <span className="keys">
        {keys.map((k) => (
          <kbd key={k}>{k}</kbd>
        ))}
      </span>
      <span>{children}</span>
    </>
  );
}
