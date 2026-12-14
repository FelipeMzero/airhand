// Tela inicial do iRemote Externo — 100% unificada à UI do iRemote Local (HomeView.tsx):
// mesmos cartões (Este dispositivo + Conectar), 9 caixinhas de ID externo + alternância IP/Hostname,
// seletor de Qualidade (presets do iRemote), 3 modos de autenticação e seção Meus dispositivos com DPAPI.
import { useEffect, useRef, useState } from "react";
import { api, type ExternalEngineState, type ExternalPeerView } from "../lib/api";
import { relativeTime } from "../lib/devices";
import { getLang, useT } from "../lib/i18n";
import { PRESETS, presetDesc, presetName } from "../lib/presets";
import { store, useStore } from "../lib/store";
import { SELF_CONNECT_ERROR, isSelfExternalPeer, isSelfExternalTarget } from "../lib/selfTarget";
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
  IconSettings,
  IconWarn,
} from "./Icons";

/** Formata IDs numéricos longos (ex.: 123456789 → 123 456 789) para leitura imediata. */
export function fmtExternalId(id: string): string {
  const digits = id.replace(/\s+/g, "");
  if (/^\d{7,12}$/.test(digits)) {
    return digits.replace(/(\d{3})(?=\d)/g, "$1 ").trim();
  }
  return id;
}

const SEARCH_FROM = 7;

export function ExternalHomeView() {
  const engine = useStore((s) => s.externalEngine);
  const [refreshing, setRefreshing] = useState(false);

  const refresh = async () => {
    if (!api.externalEngineStatus) return;
    setRefreshing(true);
    try {
      const next = await api.externalEngineStatus();
      store.setExternalEngine(next);
    } finally {
      setRefreshing(false);
    }
  };

  useEffect(() => {
    if (api.externalEngineStatus) {
      void refresh();
    }
  }, []);

  return (
    <div className="home">
      <div className="home-inner">
        <ExternalOtaBanner />
        <div className="home-hero">
          <ExternalThisDevice engine={engine} refreshing={refreshing} onRefresh={() => void refresh()} />
          <ExternalConnectCard engine={engine} />
        </div>
        <ExternalSavedPeers engine={engine} />
      </div>
    </div>
  );
}

function ExternalOtaBanner() {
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
        <button type="button" className="ghost-btn small" onClick={() => store.openSettings("updates")}>
          {t("update.whatsNew")}
        </button>
        <button type="button" className="primary-btn small" onClick={() => void api.updates?.install()}>
          {t("update.bannerAction")}
        </button>
      </div>
    </div>
  );
}

// ───────────────────────── Este dispositivo (idêntico ao host-card do iRemote Local) ─────────────────────────

function ExternalThisDevice({
  engine,
  refreshing,
  onRefresh,
}: {
  engine: ExternalEngineState | null;
  refreshing: boolean;
  onRefresh: () => void;
}) {
  const t = useT();
  const app = useStore((s) => s.app);
  const update = useStore((s) => s.update);
  const [copied, setCopied] = useState(false);
  const [svcBusy, setSvcBusy] = useState(false);
  const [regenBusy, setRegenBusy] = useState(false);
  const [svcError, setSvcError] = useState<{ message: string; source: "service" | "id" | "install" } | null>(null);
  const [regenOk, setRegenOk] = useState<string | null>(null);

  const name = app?.hostname || t("common.thisComputer");
  const rawId = engine?.deviceId ?? null;
  const id = rawId;
  const isNineDigits = !!rawId && /^\d{9}$/.test(rawId);

  useEffect(() => {
    if (engine?.serviceRunning && svcError?.source === "service") {
      setSvcError(null);
    }
  }, [engine?.serviceRunning, svcError?.source]);
  const online = !!engine?.available && isNineDigits && !!engine?.serviceRunning;
  const tone = !engine ? "muted" : online ? "good" : engine.available ? "warn" : "bad";
  const statusLabel = !engine
    ? t("host.status.starting")
    : online
      ? engine.relayServer
        ? t("extEngine.statusCustomServer")
        : t("extEngine.statusP2P")
      : engine.available
        ? !engine.serviceRunning
          ? t("extEngine.serviceStopped")
          : t("extEngine.statusWaitingId")
        : t("extEngine.statusMissing");

  const copyId = () => {
    if (!id) return;
    void navigator.clipboard?.writeText(id).then(
      () => {
        setCopied(true);
        window.setTimeout(() => setCopied(false), 1600);
      },
      () => {},
    );
  };

  const regenerateId = async () => {
    if (!api.externalRegenerateId) return;
    setRegenBusy(true);
    setSvcError(null);
    setRegenOk(null);
    try {
      const next = await api.externalRegenerateId();
      store.setExternalEngine(next);
      if (next.deviceId) {
        setRegenOk(t("extEngine.idRegenerated", { id: fmtExternalId(next.deviceId) }));
        window.setTimeout(() => setRegenOk(null), 4000);
      }
    } catch (e) {
      setSvcError({ message: e instanceof Error ? e.message : String(e), source: "id" });
    } finally {
      setRegenBusy(false);
    }
  };

  const runService = async (action: "install" | "start") => {
    if (!api.externalControlService) return;
    setSvcBusy(true);
    setSvcError(null);
    try {
      const next = await api.externalControlService(action);
      store.setExternalEngine(next);
    } catch (e) {
      setSvcError({ message: e instanceof Error ? e.message : String(e), source: "service" });
    } finally {
      setSvcBusy(false);
    }
  };

  return (
    <section className="card host-card" aria-labelledby="ext-host-title">
      <header className="card-head">
        <div className="card-heading">
          <div className="eyebrow">{t("host.title")}</div>
          <h2 id="ext-host-title" className="card-title" title={name}>
            {name}
          </h2>
        </div>
        <span className={`status-pill ${tone}`}>
          <span className="dot" />
          {statusLabel}
        </span>
      </header>

      {engine && !engine.available && (
        <div className="alert bad" role="alert">
          <IconWarn size={16} />
          <span className="alert-text">{t("extEngine.missingDetail")}</span>
          {(api.updates || api.installExternalApp) && (
            <button
              type="button"
              className="primary-btn small"
              disabled={svcBusy}
              onClick={() => {
                setSvcBusy(true);
                setSvcError(null);
                const run =
                  update?.state === "available" && api.updates
                    ? api.updates.install()
                    : api.installExternalApp
                      ? api.installExternalApp().then(() => onRefresh())
                      : api.updates?.check();
                void Promise.resolve(run)
                  .catch((e) =>
                    setSvcError({ message: e instanceof Error ? e.message : String(e), source: "install" }),
                  )
                  .finally(() => setSvcBusy(false));
              }}
            >
              <IconDownload size={14} />
              <span>{t("external.install")}</span>
            </button>
          )}
        </div>
      )}

      {engine?.available && !engine.serviceRunning && (
        <div className="alert warn" role="status">
          <IconInfo size={16} />
          <span className="alert-text">{t("extEngine.serviceStoppedHint")}</span>
          <button
            type="button"
            className="primary-btn small"
            disabled={svcBusy}
            onClick={() => void runService(engine.serviceInstalled ? "start" : "install")}
          >
            {svcBusy ? <span className="spinner tiny" /> : null}
            <span>{t(engine.serviceInstalled ? "extEngine.serviceStart" : "extEngine.serviceInstall")}</span>
          </button>
        </div>
      )}

      {engine?.available && (!isNineDigits || engine.lastError) && (
        <div className="alert warn" role="alert">
          <IconWarn size={15} />
          <span className="alert-text">
            {engine.lastError || t("extEngine.idMissingError")}
          </span>
          {api.externalRegenerateId && (
            <button
              type="button"
              className="primary-btn small"
              disabled={regenBusy || svcBusy}
              onClick={() => void regenerateId()}
            >
              {regenBusy ? <span className="spinner tiny" /> : <IconRefresh size={13} />}
              <span>{t("extEngine.regenerateId")}</span>
            </button>
          )}
        </div>
      )}

      {svcError && (
        <div className="alert bad" role="alert">
          <IconWarn size={15} />
          <span className="alert-text">{svcError.message}</span>
          {api.externalRegenerateId && (svcError.source === "id" || !isNineDigits) && (
            <button
              type="button"
              className="ghost-btn small"
              disabled={regenBusy || svcBusy}
              onClick={() => void regenerateId()}
            >
              <span>{t("extEngine.regenerateId")}</span>
            </button>
          )}
          <button
            type="button"
            className="icon-btn"
            aria-label={t("session.close")}
            title={t("session.close")}
            onClick={() => setSvcError(null)}
          >
            <IconClose size={14} />
          </button>
        </div>
      )}

      {regenOk && (
        <div className="alert" role="status">
          <IconCheck size={15} />
          <span className="alert-text">{regenOk}</span>
        </div>
      )}

      <div className="codes">
        <div className="code-main">
          <div className="code-label">
            <span>{t("extEngine.idLabel")}</span>
            <span className="code-tools">
              <button
                type="button"
                className="icon-btn"
                title={t("host.copyCode")}
                aria-label={t("host.copyCode")}
                disabled={!id}
                onClick={copyId}
              >
                {copied ? <IconCheck size={15} /> : <IconCopy size={15} />}
              </button>
              <button
                type="button"
                className="icon-btn"
                title={t("extEngine.refreshId")}
                aria-label={t("extEngine.refreshId")}
                disabled={refreshing || regenBusy}
                onClick={onRefresh}
              >
                <IconRefresh size={15} className={refreshing ? "spin" : undefined} />
              </button>
              {api.externalRegenerateId && engine?.available && (
                <button
                  type="button"
                  className="ghost-btn small"
                  title={t("extEngine.regenerateIdHint")}
                  disabled={regenBusy || svcBusy}
                  onClick={() => void regenerateId()}
                >
                  {regenBusy ? <span className="spinner tiny" /> : null}
                  <span>{t("extEngine.regenerateIdShort")}</span>
                </button>
              )}
            </span>
          </div>
          {id ? (
            <button
              type="button"
              className={`big-code ${copied ? "copied" : ""}`}
              title={t("host.clickToCopy")}
              onClick={copyId}
            >
              {fmtExternalId(id)}
              <span className="copied-flag" aria-live="polite">
                {copied ? t("common.copied") : ""}
              </span>
            </button>
          ) : (
            <div className="big-code placeholder" aria-hidden>
              ––– ––– –––
            </div>
          )}
        </div>

        <div className="pairing-row">
          <span className="pairing-icon">
            <IconKey size={15} />
          </span>
          <span className="pairing-text">
            <span className="pairing-label">{t("extEngine.remotePasswordTitle")}</span>
            <span className="pairing-hint">
              {engine?.hasPermanentPassword
                ? t("extEngine.remotePasswordActive")
                : t("extEngine.remotePasswordNotSet")}
            </span>
          </span>
          <button
            type="button"
            className={engine?.hasPermanentPassword ? "ghost-btn small" : "primary-btn small"}
            onClick={() => store.openSettings("host")}
          >
            <IconSettings size={14} />
            <span>{t(engine?.hasPermanentPassword ? "extEngine.managePassword" : "extEngine.setupPassword")}</span>
          </button>
        </div>
      </div>

      <p className="card-foot">{t("extEngine.shareHint")}</p>
    </section>
  );
}

// ───────────────────────── Conectar (idêntico ao connect-card do iRemote Local) ─────────────────────────

function ExternalConnectCard({ engine }: { engine: ExternalEngineState | null }) {
  const t = useT();
  const app = useStore((s) => s.app);
  const preset = useStore((s) => s.draft.preset);
  const homeFocus = useStore((s) => s.homeFocus);
  const defaultPassword = useStore((s) => s.unattendedPassword);
  const searchHistory = useStore((s) => s.searchHistory);
  const inputs = useRef<(HTMLInputElement | null)[]>([]);

  const [connectMode, setConnectMode] = useState<"id" | "host">("id");
  const [digits, setDigits] = useState<string[]>(() => Array(9).fill(""));
  const [hostTarget, setHostTarget] = useState("");
  const [authMode, setAuthMode] = useState<"password" | "consent" | "temporary">("password");
  const [password, setPassword] = useState("");
  const [savePassword, setSavePassword] = useState(true);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [feedback, setFeedback] = useState<string | null>(null);

  useEffect(() => {
    if (connectMode !== "id") return;
    const i = digits.findIndex((d) => !d);
    inputs.current[i < 0 ? 8 : i]?.focus();
  }, [homeFocus, connectMode]);

  const idCode = digits.join("");
  const targetRaw = connectMode === "id" ? idCode : hostTarget.trim();
  const cleanPeer = targetRaw.replace(/\s+/g, "");
  const ready = connectMode === "id" ? /^\d{7,12}$/.test(cleanPeer) : cleanPeer.length >= 3;
  const matchedPeer = cleanPeer
    ? engine?.savedPeers.find((p) => p.id.toLowerCase() === cleanPeer.toLowerCase())
    : undefined;
  const canConnect = ready && !busy && !!engine?.available;

  const setFrom = (start: number, text: string) => {
    const trimmed = text.trim();
    // Se colar IP (ex.: 192.168.1.50) ou hostname, alterna automaticamente para IP / Hostname (igual ao iRemote Local)
    if (start === 0 && /[a-zA-Z.:]/.test(trimmed) && !/^[\d\s]+$/.test(trimmed)) {
      setConnectMode("host");
      setHostTarget(trimmed);
      setError(null);
      return;
    }
    const only = text.replace(/\D/g, "");
    if (!only) return;
    // Se o ID colado tiver mais de 9 dígitos (ex.: 10 dígitos), muda para campo livre para não truncar
    if (start === 0 && only.length > 9) {
      setConnectMode("host");
      setHostTarget(only);
      setError(null);
      return;
    }
    const next = [...digits];
    let i = start;
    for (const ch of only) {
      if (i > 8) break;
      next[i++] = ch;
    }
    setDigits(next);
    setError(null);
    inputs.current[Math.min(i, 8)]?.focus();
  };

  const connect = async (mode: "desktop" | "file-transfer") => {
    if (!canConnect || !api.externalConnectPeer) return;
    if (isSelfExternalTarget(targetRaw, engine?.deviceId, app?.hostname, app?.localIps)) {
      setError(SELF_CONNECT_ERROR);
      setFeedback(null);
      return;
    }
    setBusy(true);
    setError(null);
    setFeedback(null);
    try {
      store.addSearchHistory(targetRaw);
      const next = await api.externalConnectPeer({
        peerId: targetRaw,
        authMode,
        password: authMode === "consent" ? null : password.trim() || null,
        mode,
        quality: preset,
        saveDevice: true,
        savePassword: authMode === "password" && savePassword && password.trim().length > 0,
        useDefaultPassword: authMode === "password",
      });
      store.setExternalEngine(next);
      setFeedback(t("extEngine.sessionStarted", { id: fmtExternalId(cleanPeer) }));
      window.setTimeout(() => setFeedback(null), 3500);
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    } finally {
      setBusy(false);
    }
  };

  return (
    <section className="card connect-card" aria-labelledby="ext-connect-title">
      <header className="card-head">
        <div className="card-heading">
          <div className="eyebrow">{t("connect.eyebrow")}</div>
          <h2 id="ext-connect-title" className="card-title">
            {t("connect.title")}
          </h2>
        </div>
        <div className="segmented small" role="group" aria-label={t("connect.title")}>
          <button
            type="button"
            className={connectMode === "id" ? "active" : ""}
            aria-pressed={connectMode === "id"}
            disabled={busy}
            onClick={() => {
              setConnectMode("id");
              setError(null);
            }}
          >
            {t("connect.modeCode")}
          </button>
          <button
            type="button"
            className={connectMode === "host" ? "active" : ""}
            aria-pressed={connectMode === "host"}
            disabled={busy}
            onClick={() => {
              setConnectMode("host");
              setError(null);
            }}
          >
            {t("connect.modeHost")}
          </button>
        </div>
      </header>

      {connectMode === "id" ? (
        <div className="field">
          <div className="field-label">
            <span>
              {t("extEngine.remoteIdLabel")}
              {matchedPeer?.alias && (
                <span className="field-known">{t("devices.known", { name: matchedPeer.alias })}</span>
              )}
            </span>
            {idCode.length > 0 && !busy && (
              <button
                type="button"
                className="text-btn"
                onClick={() => (setDigits(Array(9).fill("")), setError(null), inputs.current[0]?.focus())}
              >
                {t("connect.clear")}
              </button>
            )}
          </div>
          <div
            className={`code-inputs ext-9 ${error ? "invalid" : ""}`}
            onPaste={(e) => (e.preventDefault(), setFrom(0, e.clipboardData.getData("text")))}
          >
            {digits.map((d, i) => (
              <input
                key={i}
                ref={(el) => {
                  inputs.current[i] = el;
                }}
                className={`code-box ${d ? "filled" : ""} ${i === 3 || i === 6 ? "gap" : ""}`}
                value={d}
                inputMode="numeric"
                autoComplete="off"
                maxLength={1}
                disabled={busy}
                aria-label={`${t("extEngine.remoteIdLabel")} ${i + 1}`}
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
                    setDigits(next);
                    setError(null);
                  } else if (e.key === "Delete") {
                    e.preventDefault();
                    const next = [...digits];
                    next[i] = "";
                    setDigits(next);
                    setError(null);
                  } else if (e.key === "ArrowLeft" && i > 0) inputs.current[i - 1]?.focus();
                  else if (e.key === "ArrowRight" && i < 8) inputs.current[i + 1]?.focus();
                  else if (e.key === "Home") inputs.current[0]?.focus();
                  else if (e.key === "End") inputs.current[8]?.focus();
                  else if (e.key === "Enter") void connect("desktop");
                }}
              />
            ))}
          </div>
          <div className="field-hint">{t("extEngine.remoteIdHint")}</div>
        </div>
      ) : (
        <div className="field">
          <div className="field-label">
            <span>{t("connect.hostLabel")}</span>
            {hostTarget.length > 0 && !busy && (
              <button type="button" className="text-btn" onClick={() => (setHostTarget(""), setError(null))}>
                {t("connect.clear")}
              </button>
            )}
          </div>
          <input
            list="iremote-ext-history"
            className={`text-input ${error ? "invalid" : ""}`}
            value={hostTarget}
            placeholder={t("extEngine.remoteIdPlaceholder")}
            autoComplete="off"
            disabled={busy}
            autoFocus
            onChange={(e) => {
              setHostTarget(e.target.value);
              setError(null);
            }}
            onKeyDown={(e) => {
              if (e.key === "Enter") void connect("desktop");
            }}
          />
          {searchHistory.filter((item) => !isSelfExternalTarget(item, engine?.deviceId, app?.hostname, app?.localIps)).length > 0 && (
            <datalist id="iremote-ext-history">
              {searchHistory
                .filter((item) => !isSelfExternalTarget(item, engine?.deviceId, app?.hostname, app?.localIps))
                .map((item) => (
                  <option key={item} value={item} />
                ))}
            </datalist>
          )}
          <div className="field-hint">{t("extEngine.remoteIdHint")}</div>
        </div>
      )}

      {/* 3 modos de autenticação idênticos ao iRemote Local */}
      <div className="field">
        <div className="segmented" role="group" aria-label={t("connect.unattendedPassword")}>
          <button
            type="button"
            className={authMode === "password" ? "active" : ""}
            aria-pressed={authMode === "password"}
            disabled={busy}
            onClick={() => setAuthMode("password")}
          >
            {t("connect.authPassword")}
          </button>
          <button
            type="button"
            className={authMode === "consent" ? "active" : ""}
            aria-pressed={authMode === "consent"}
            disabled={busy}
            onClick={() => setAuthMode("consent")}
          >
            {t("connect.authConsent")}
          </button>
          <button
            type="button"
            className={authMode === "temporary" ? "active" : ""}
            aria-pressed={authMode === "temporary"}
            disabled={busy}
            onClick={() => setAuthMode("temporary")}
          >
            {t("connect.authPairing")}
          </button>
        </div>

        {authMode === "password" && (
          <>
            <input
              type="password"
              className="text-input"
              style={{ marginTop: 8 }}
              value={password}
              placeholder={
                matchedPeer?.hasSavedPassword
                  ? t("extEngine.peerSavedPasswordPlaceholder")
                  : defaultPassword
                    ? t("extEngine.defaultSavedPasswordPlaceholder")
                    : t("extEngine.passwordPlaceholder")
              }
              autoComplete="current-password"
              disabled={busy}
              onChange={(e) => setPassword(e.target.value)}
              onKeyDown={(e) => {
                if (e.key === "Enter") void connect("desktop");
              }}
            />
            <label className="remember-check">
              <input
                type="checkbox"
                checked={savePassword}
                disabled={busy}
                onChange={(e) => setSavePassword(e.target.checked)}
              />
              <span>{t("extEngine.rememberPeerPassword")}</span>
            </label>
          </>
        )}

        {authMode === "consent" && (
          <div className="field-hint" style={{ marginTop: 8 }}>
            {t("connect.consentHint")}
          </div>
        )}

        {authMode === "temporary" && (
          <input
            type="text"
            className="pairing-input"
            style={{ marginTop: 8 }}
            value={password}
            inputMode="numeric"
            placeholder="000 000"
            autoComplete="off"
            disabled={busy}
            onChange={(e) => setPassword(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === "Enter") void connect("desktop");
            }}
          />
        )}
      </div>

      {/* Seletor de Qualidade idêntico ao iRemote Local */}
      <div className="field">
        <div className="field-label">
          <span>{t("connect.quality")}</span>
        </div>
        <div className="segmented presets" role="group" aria-label={t("connect.quality")}>
          {PRESETS.map((p) => (
            <button
              key={p.id}
              type="button"
              className={preset === p.id ? "active" : ""}
              aria-pressed={preset === p.id}
              title={presetDesc(p.id)}
              onClick={() => store.patchDraft({ preset: p.id })}
              disabled={busy}
            >
              {presetName(p.id)}
            </button>
          ))}
        </div>
        <div className="field-hint">{presetDesc(preset)}</div>
      </div>

      {error && (
        <div className="alert bad" role="alert">
          <IconWarn size={16} />
          <span className="alert-text">{error}</span>
        </div>
      )}

      {feedback && (
        <div className="alert" role="status">
          <IconCheck size={16} />
          <span className="alert-text">{feedback}</span>
        </div>
      )}

      <div className="card-actions">
        <button type="button" className="primary-btn large" disabled={!canConnect} onClick={() => void connect("desktop")}>
          {busy && <span className="spinner" />}
          <span>{busy ? t("connect.busy") : t("connect.go")}</span>
        </button>
        <button
          type="button"
          className="ghost-btn large"
          disabled={!canConnect}
          onClick={() => void connect("file-transfer")}
        >
          <span>{t("extEngine.fileTransfer")}</span>
        </button>
      </div>
    </section>
  );
}

// ───────────────────────── Meus dispositivos (100% igual ao MyDevices do iRemote Local) ─────────────────────────

function ExternalSavedPeers({ engine }: { engine: ExternalEngineState | null }) {
  const t = useT();
  const preset = useStore((s) => s.draft.preset);
  const favorites = useStore((s) => s.favorites);
  const peers = engine?.savedPeers ?? [];
  const [query, setQuery] = useState("");
  const [editingId, setEditingId] = useState<string | null>(null);
  const [pwPeerId, setPwPeerId] = useState<string | null>(null);
  const [pwDraft, setPwDraft] = useState("");
  const [busyId, setBusyId] = useState<string | null>(null);

  if (peers.length === 0) {
    return (
      <section className="devices">
        <div className="section-head">
          <h2 className="section-title">{t("devices.title")}</h2>
        </div>
        <p className="devices-empty">{t("devices.empty")}</p>
      </section>
    );
  }

  const app = useStore((s) => s.app);
  const favSet = new Set(favorites);
  const q = query.trim().toLowerCase();
  const shown = peers
    .filter((p) => !isSelfExternalPeer(p, engine?.deviceId, app?.hostname, app?.localIps))
    .filter((p) => !q || p.id.toLowerCase().includes(q) || (p.alias ?? "").toLowerCase().includes(q))
    .sort((a, b) => Number(favSet.has(b.id)) - Number(favSet.has(a.id)));

  const reconnect = async (peer: ExternalPeerView, mode: "desktop" | "file-transfer") => {
    if (!api.externalConnectPeer) return;
    if (isSelfExternalPeer(peer, engine?.deviceId, app?.hostname, app?.localIps)) return;
    setBusyId(peer.id);
    try {
      const next = await api.externalConnectPeer({
        peerId: peer.id,
        authMode: "password",
        password: null,
        mode,
        quality: preset,
        saveDevice: true,
        savePassword: false,
        useDefaultPassword: true,
      });
      store.setExternalEngine(next);
    } finally {
      setBusyId(null);
    }
  };

  const commitRename = async (id: string, value: string | null) => {
    setEditingId(null);
    if (value === null || !api.externalManagePeer) return;
    const next = await api.externalManagePeer({ action: "rename", peerId: id, alias: value.trim() || null });
    store.setExternalEngine(next);
  };

  const commitPeerPassword = async (id: string) => {
    if (!api.externalManagePeer || !pwDraft.trim()) return;
    const next = await api.externalManagePeer({ action: "setPassword", peerId: id, password: pwDraft.trim() });
    store.setExternalEngine(next);
    setPwPeerId(null);
    setPwDraft("");
  };

  const clearPeerPassword = async (id: string) => {
    if (!api.externalManagePeer) return;
    const next = await api.externalManagePeer({ action: "clearPassword", peerId: id });
    store.setExternalEngine(next);
  };

  const removePeer = async (id: string) => {
    if (!api.externalManagePeer) return;
    store.removeFavorite(id);
    const next = await api.externalManagePeer({ action: "remove", peerId: id });
    store.setExternalEngine(next);
  };

  const localeTag = getLang() === "pt" ? "pt-BR" : "en";

  return (
    <section className="devices" aria-labelledby="ext-devices-title">
      <div className="section-head">
        <h2 id="ext-devices-title" className="section-title">
          {t("devices.title")}
          <span className="count">{peers.length}</span>
        </h2>
        {peers.length >= SEARCH_FROM ? (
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
          <span className="section-hint">{t("devices.hint")}</span>
        )}
      </div>

      <div className="device-grid">
        {shown.map((peer) => {
          const title = peer.alias || fmtExternalId(peer.id);
          const pinned = favSet.has(peer.id);
          const editing = editingId === peer.id;
          const off = busyId === peer.id;
          const status = peer.lastUsed > 0 ? relativeTime(peer.lastUsed, Date.now(), localeTag) : "";
          return (
            <div
              key={peer.id}
              role="button"
              tabIndex={0}
              className={`device-item ${off ? "disabled" : ""} ${editing ? "editing" : ""}`}
              style={pwPeerId === peer.id ? { flexWrap: "wrap" } : undefined}
              title={[peer.alias, fmtExternalId(peer.id)].filter(Boolean).join(" · ")}
              aria-disabled={off}
              onClick={() => !off && !editing && pwPeerId !== peer.id && void reconnect(peer, "desktop")}
              onKeyDown={(e) => {
                if ((e.key === "Enter" || e.key === " ") && !off && !editing && pwPeerId !== peer.id) {
                  e.preventDefault();
                  void reconnect(peer, "desktop");
                }
              }}
            >
              <span className="avatar">{title.slice(0, 1).toUpperCase()}</span>
              <span className="device-meta">
                {editing ? (
                  <input
                    className="device-rename"
                    autoFocus
                    defaultValue={peer.alias ?? ""}
                    maxLength={60}
                    aria-label={t("devices.rename")}
                    onClick={(e) => e.stopPropagation()}
                    onFocus={(e) => e.target.select()}
                    onKeyDown={(e) => {
                      e.stopPropagation();
                      if (e.key === "Enter") void commitRename(peer.id, e.currentTarget.value);
                      else if (e.key === "Escape") void commitRename(peer.id, null);
                    }}
                    onBlur={(e) => void commitRename(peer.id, e.currentTarget.value)}
                  />
                ) : (
                  <span className="device-name">
                    {pinned && (
                      <span className="fav-star" aria-hidden="true">
                        ★{" "}
                      </span>
                    )}
                    {title}
                    {peer.hasSavedPassword && (
                      <span
                        className="badge"
                        style={{ marginLeft: 6 }}
                        title={t("extEngine.peerSavedPasswordBadge")}
                      >
                        <IconKey size={11} />
                      </span>
                    )}
                  </span>
                )}
                <span className="device-sub">
                  <span className="device-code">{fmtExternalId(peer.id)}</span>
                  {status && <span className="ellipsis">· {status}</span>}
                </span>
              </span>

              {!editing && (
                <span className="device-actions">
                  <button
                    type="button"
                    className={`icon-btn pin-btn ${pinned ? "pinned" : ""}`}
                    title={t(pinned ? "devices.unpin" : "devices.pin")}
                    aria-label={t(pinned ? "devices.unpin" : "devices.pin")}
                    onClick={(e) => {
                      e.stopPropagation();
                      store.toggleFavorite(peer.id);
                    }}
                  >
                    {pinned ? "★" : "☆"}
                  </button>
                  <button
                    type="button"
                    className="icon-btn"
                    title={t("extEngine.peerPasswordAction")}
                    aria-label={t("extEngine.peerPasswordAction")}
                    onClick={(e) => {
                      e.stopPropagation();
                      setPwPeerId(pwPeerId === peer.id ? null : peer.id);
                      setPwDraft("");
                    }}
                  >
                    <IconKey size={14} />
                  </button>
                  <button
                    type="button"
                    className="icon-btn"
                    title={t("devices.rename")}
                    aria-label={t("devices.rename")}
                    onClick={(e) => {
                      e.stopPropagation();
                      setEditingId(peer.id);
                    }}
                  >
                    <IconPencil size={13} />
                  </button>
                  <button
                    type="button"
                    className="icon-btn"
                    title={t("devices.forget")}
                    aria-label={t("devices.forget")}
                    onClick={(e) => {
                      e.stopPropagation();
                      void removePeer(peer.id);
                    }}
                  >
                    <IconClose size={13} />
                  </button>
                </span>
              )}

              {pwPeerId === peer.id && (
                <div className="device-pw-bar" onClick={(e) => e.stopPropagation()}>
                  <input
                    type="password"
                    className="text-input"
                    value={pwDraft}
                    placeholder={t("extEngine.passwordPlaceholder")}
                    autoFocus
                    onChange={(e) => setPwDraft(e.target.value)}
                    onKeyDown={(e) => {
                      e.stopPropagation();
                      if (e.key === "Enter") void commitPeerPassword(peer.id);
                      if (e.key === "Escape") (setPwPeerId(null), setPwDraft(""));
                    }}
                  />
                  <button
                    type="button"
                    className="primary-btn small"
                    disabled={!pwDraft.trim()}
                    onClick={() => void commitPeerPassword(peer.id)}
                  >
                    {t("host.localPasswordSave")}
                  </button>
                  {peer.hasSavedPassword && (
                    <button
                      type="button"
                      className="danger-ghost small"
                      onClick={() => {
                        void clearPeerPassword(peer.id);
                        setPwPeerId(null);
                      }}
                    >
                      {t("host.localPasswordClear")}
                    </button>
                  )}
                  <button
                    type="button"
                    className="icon-btn"
                    onClick={() => (setPwPeerId(null), setPwDraft(""))}
                  >
                    <IconClose size={13} />
                  </button>
                </div>
              )}
            </div>
          );
        })}
      </div>
      {shown.length === 0 && <p className="devices-empty">{t("devices.noMatch")}</p>}
    </section>
  );
}
