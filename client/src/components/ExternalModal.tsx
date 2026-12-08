// Modal de Acesso Externo (iRemote Externo / RustDesk — sem servidor próprio).
import { useEffect, useRef, useState } from "react";
import { api, type ExternalAppStatus } from "../lib/api";
import { useT } from "../lib/i18n";
import { IconClose, IconDownload, IconExternal, IconWarn } from "./Icons";

export function ExternalModal({ open, onClose }: { open: boolean; onClose: () => void }) {
  const t = useT();
  const ref = useRef<HTMLDialogElement>(null);
  const [status, setStatus] = useState<ExternalAppStatus | null>(null);
  const [peerId, setPeerId] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    const d = ref.current;
    if (!d) return;
    if (open && !d.open) {
      setError(null);
      d.showModal();
      void api.externalAppStatus?.().then(setStatus).catch(() => {});
    } else if (!open && d.open) {
      d.close();
    }
  }, [open]);

  const handleOpen = async () => {
    setBusy(true);
    setError(null);
    try {
      await api.launchExternalApp?.(peerId.trim() || null);
      onClose();
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    } finally {
      setBusy(false);
    }
  };

  const handleInstall = async () => {
    setBusy(true);
    setError(null);
    try {
      await api.installExternalApp?.();
      const updated = await api.externalAppStatus?.();
      if (updated) setStatus(updated);
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    } finally {
      setBusy(false);
    }
  };

  return (
    <dialog
      ref={ref}
      className="dialog external-dialog"
      aria-labelledby="ext-title"
      onClose={onClose}
      data-tauri-drag-region="false"
    >
      {open && (
        <>
          <div className="dialog-icon">
            <IconExternal size={20} />
          </div>
          <h1 id="ext-title" className="dialog-title">
            {t("external.title")}
          </h1>
          <p className="dialog-body">{t("external.desc")}</p>

          <div className="ext-status-row">
            {status?.installed ? (
              <span className="status-pill good">
                <span className="dot" />
                {t("external.installedBadge")} ({status.variant === "rustdesk" ? "RustDesk" : "iRemote Externo"})
              </span>
            ) : (
              <span className="status-pill muted">
                <span className="dot" />
                {t("external.notInstalled")}
              </span>
            )}
          </div>

          {status?.installed && (
            <div className="field" style={{ textAlign: "left", marginTop: 10 }}>
              <input
                className="text-input"
                value={peerId}
                placeholder="ID remoto opcional (ex.: 123 456 789)…"
                disabled={busy}
                onChange={(e) => setPeerId(e.target.value)}
                onKeyDown={(e) => {
                  if (e.key === "Enter") void handleOpen();
                }}
              />
            </div>
          )}

          {error && (
            <div className="alert bad" role="alert" style={{ marginTop: 10, textAlign: "left" }}>
              <IconWarn size={15} />
              <span className="alert-text">{error}</span>
            </div>
          )}

          <div className="dialog-actions" style={{ marginTop: 14 }}>
            <button type="button" className="ghost-btn" disabled={busy} onClick={onClose}>
              <IconClose size={14} />
              <span>{t("confirm.cancel")}</span>
            </button>
            {status?.installed ? (
              <button type="button" className="primary-btn" disabled={busy} onClick={() => void handleOpen()}>
                <IconExternal size={14} />
                <span>{t("external.open")}</span>
              </button>
            ) : (
              <button type="button" className="primary-btn" disabled={busy} onClick={() => void handleInstall()}>
                {busy ? <span className="spinner tiny" /> : <IconDownload size={14} />}
                <span>{busy ? t("external.installing") : t("external.install")}</span>
              </button>
            )}
          </div>
        </>
      )}
    </dialog>
  );
}
