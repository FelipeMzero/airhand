// Tela inicial do iRemote Externo (motor RustDesk P2P embarcado — sem servidor próprio).
// Mantém exatamente o mesmo layout, identidade (HRMJ + ISMS) e método de conexão em 3 modos do iRemote Local,
// com atalho direto para o cadastro pós-instalação da senha de acesso remoto nas Configurações.
import { useEffect, useState } from "react";
import { api, type ExternalEngineState, type ExternalPeerView } from "../lib/api";
import { relativeTime } from "../lib/devices";
import { getLang, useT } from "../lib/i18n";
import { store, useStore } from "../lib/store";
import {
  IconCheck,
  IconClose,
  IconCopy,
  IconDownload,
  IconInfo,
  IconKey,
  IconPencil,
  IconRefresh,
  IconSettings,
  IconTrash,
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
    if (!engine && api.externalEngineStatus) {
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
  const [copied, setCopied] = useState(false);
  const [svcBusy, setSvcBusy] = useState(false);
  const [svcError, setSvcError] = useState<string | null>(null);

  const name = app?.hostname || t("common.thisComputer");
  const id = engine?.deviceId ?? null;
  const online = !!engine?.available && !!id;
  const tone = !engine ? "muted" : online ? "good" : engine.available ? "warn" : "bad";
  const statusLabel = !engine
    ? t("host.status.starting")
    : online
      ? engine.relayServer
        ? t("extEngine.statusCustomServer")
        : t("extEngine.statusP2P")
      : engine.available
        ? t("extEngine.statusWaitingId")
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

  const runService = async (action: "install" | "start") => {
    if (!api.externalControlService) return;
    setSvcBusy(true);
    setSvcError(null);
    try {
      const next = await api.externalControlService(action);
      store.setExternalEngine(next);
    } catch (e) {
      setSvcError(e instanceof Error ? e.message : String(e));
    } finally {
      setSvcBusy(false);
    }
  };

  return (
    <section className="card host-card" aria-labelledby="ext-host-title">
      <header className="card-head">
        <div className="card-heading">
          <div className="eyebrow">{t("extEngine.thisDeviceEyebrow")}</div>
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

      {svcError && (
        <div className="alert bad" role="alert">
          <IconWarn size={15} />
          <span className="alert-text">{svcError}</span>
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
                title={t("common.copy")}
                aria-label={t("common.copy")}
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
                disabled={refreshing}
                onClick={onRefresh}
              >
                <IconRefresh size={15} className={refreshing ? "spin" : undefined} />
              </button>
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

function ExternalConnectCard({ engine }: { engine: ExternalEngineState | null }) {
  const t = useT();
  const defaultPassword = useStore((s) => s.unattendedPassword);
  const searchHistory = useStore((s) => s.searchHistory);
  const [peerId, setPeerId] = useState("");
  const [authMode, setAuthMode] = useState<"password" | "consent" | "temporary">("password");
  const [password, setPassword] = useState("");
  const [savePassword, setSavePassword] = useState(true);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [feedback, setFeedback] = useState<string | null>(null);

  const cleanPeer = peerId.replace(/\s+/g, "").trim();
  const matchedPeer = cleanPeer
    ? engine?.savedPeers.find((p) => p.id.toLowerCase() === cleanPeer.toLowerCase())
    : undefined;
  const canConnect = cleanPeer.length >= 4 && !busy && !!engine?.available;

  const connect = async (mode: "desktop" | "file-transfer") => {
    if (!canConnect || !api.externalConnectPeer) return;
    setBusy(true);
    setError(null);
    setFeedback(null);
    try {
      store.addSearchHistory(peerId.trim());
      const next = await api.externalConnectPeer({
        peerId: peerId.trim(),
        authMode,
        password: authMode === "consent" ? null : password.trim() || null,
        mode,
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
            {t("extEngine.connectTitle")}
          </h2>
        </div>
        <span className="badge">{t("extEngine.noServerBadge")}</span>
      </header>

      <div className="field">
        <div className="field-label">
          <span>
            {t("extEngine.remoteIdLabel")}
            {matchedPeer?.alias && (
              <span className="field-known">{t("devices.known", { name: matchedPeer.alias })}</span>
            )}
          </span>
          {peerId.length > 0 && !busy && (
            <button type="button" className="text-btn" onClick={() => (setPeerId(""), setError(null))}>
              {t("connect.clear")}
            </button>
          )}
        </div>
        <input
          list="iremote-ext-history"
          className={`text-input mono ${error ? "invalid" : ""}`}
          value={peerId}
          placeholder={t("extEngine.remoteIdPlaceholder")}
          autoComplete="off"
          disabled={busy}
          onChange={(e) => {
            setPeerId(e.target.value);
            setError(null);
          }}
          onKeyDown={(e) => {
            if (e.key === "Enter") void connect("desktop");
          }}
        />
        {searchHistory.length > 0 && (
          <datalist id="iremote-ext-history">
            {searchHistory.map((item) => (
              <option key={item} value={item} />
            ))}
          </datalist>
        )}
        <div className="field-hint">{t("extEngine.remoteIdHint")}</div>
      </div>

      {/* Mesmo seletor em 3 modos do iRemote Local */}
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
            <label className="check-row" style={{ marginTop: 6 }}>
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
            className="text-input mono"
            style={{ marginTop: 8 }}
            value={password}
            placeholder={t("extEngine.tempPasswordPlaceholder")}
            autoComplete="off"
            disabled={busy}
            onChange={(e) => setPassword(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === "Enter") void connect("desktop");
            }}
          />
        )}
      </div>

      {error && (
        <div className="alert bad" role="alert">
          <IconWarn size={15} />
          <span className="alert-text">{error}</span>
        </div>
      )}

      {feedback && (
        <div className="alert" role="status">
          <IconCheck size={15} />
          <span className="alert-text">{feedback}</span>
        </div>
      )}

      <div className="connect-actions">
        <button
          type="button"
          className="primary-btn"
          disabled={!canConnect}
          onClick={() => void connect("desktop")}
        >
          {busy ? <span className="spinner tiny" /> : null}
          <span>{t("connect.go")}</span>
        </button>
        <button
          type="button"
          className="ghost-btn"
          disabled={!canConnect}
          onClick={() => void connect("file-transfer")}
        >
          <span>{t("extEngine.fileTransfer")}</span>
        </button>
      </div>
    </section>
  );
}

function ExternalSavedPeers({ engine }: { engine: ExternalEngineState | null }) {
  const t = useT();
  const peers = engine?.savedPeers ?? [];
  const [editingId, setEditingId] = useState<string | null>(null);
  const [aliasDraft, setAliasDraft] = useState("");
  const [pwPeerId, setPwPeerId] = useState<string | null>(null);
  const [pwDraft, setPwDraft] = useState("");
  const [busyId, setBusyId] = useState<string | null>(null);

  if (peers.length === 0) return null;

  const reconnect = async (peer: ExternalPeerView, mode: "desktop" | "file-transfer") => {
    if (!api.externalConnectPeer) return;
    setBusyId(peer.id);
    try {
      const next = await api.externalConnectPeer({
        peerId: peer.id,
        authMode: "password",
        password: null,
        mode,
        saveDevice: true,
        savePassword: false,
        useDefaultPassword: true,
      });
      store.setExternalEngine(next);
    } finally {
      setBusyId(null);
    }
  };

  const commitRename = async (id: string) => {
    setEditingId(null);
    if (!api.externalManagePeer) return;
    const next = await api.externalManagePeer({ action: "rename", peerId: id, alias: aliasDraft.trim() || null });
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
    const next = await api.externalManagePeer({ action: "remove", peerId: id });
    store.setExternalEngine(next);
  };

  return (
    <section className="devices-section" aria-labelledby="ext-devices-title">
      <div className="section-head">
        <h2 id="ext-devices-title" className="section-title">
          {t("devices.title")}
        </h2>
        <span className="section-count">{peers.length}</span>
      </div>
      <div className="device-grid">
        {peers.map((peer) => {
          const title = peer.alias || fmtExternalId(peer.id);
          return (
            <div key={peer.id} className="device-card">
              <div className="device-main">
                <span className="avatar">{title.slice(0, 1).toUpperCase()}</span>
                <div className="device-info">
                  {editingId === peer.id ? (
                    <input
                      className="text-input small"
                      value={aliasDraft}
                      autoFocus
                      onChange={(e) => setAliasDraft(e.target.value)}
                      onBlur={() => void commitRename(peer.id)}
                      onKeyDown={(e) => {
                        if (e.key === "Enter") void commitRename(peer.id);
                        if (e.key === "Escape") setEditingId(null);
                      }}
                    />
                  ) : (
                    <div className="device-name-row">
                      <span className="device-name" title={title}>
                        {title}
                      </span>
                      {peer.hasSavedPassword && (
                        <span className="badge" title={t("extEngine.peerSavedPasswordBadge")}>
                          <IconKey size={11} />
                        </span>
                      )}
                    </div>
                  )}
                  <div className="device-sub mono">
                    {fmtExternalId(peer.id)}
                    {peer.lastUsed > 0 && ` · ${relativeTime(peer.lastUsed, Date.now(), getLang())}`}
                  </div>
                </div>
              </div>

              {pwPeerId === peer.id && (
                <div className="local-pw-row" style={{ marginTop: 8 }}>
                  <input
                    type="password"
                    className="text-input small"
                    value={pwDraft}
                    placeholder={t("extEngine.passwordPlaceholder")}
                    autoFocus
                    onChange={(e) => setPwDraft(e.target.value)}
                    onKeyDown={(e) => {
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

              <div className="device-actions">
                <button
                  type="button"
                  className="primary-btn small"
                  disabled={busyId === peer.id}
                  onClick={() => void reconnect(peer, "desktop")}
                >
                  {t("connect.go")}
                </button>
                <button
                  type="button"
                  className="icon-btn"
                  title={t("extEngine.peerPasswordAction")}
                  onClick={() => {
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
                  onClick={() => {
                    setEditingId(peer.id);
                    setAliasDraft(peer.alias ?? "");
                  }}
                >
                  <IconPencil size={14} />
                </button>
                <button
                  type="button"
                  className="icon-btn danger"
                  title={t("devices.forget")}
                  onClick={() => void removePeer(peer.id)}
                >
                  <IconTrash size={14} />
                </button>
              </div>
            </div>
          );
        })}
      </div>
    </section>
  );
}
