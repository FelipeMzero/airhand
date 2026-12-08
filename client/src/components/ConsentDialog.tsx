// Modal exibido na máquina host quando um técnico solicita acesso interativo ("Aceitar / Recusar").
import { useEffect, useRef, useState } from "react";
import { api } from "../lib/api";
import { useT } from "../lib/i18n";
import { useStore } from "../lib/store";
import { IconCheck, IconClose, IconKey } from "./Icons";

export function ConsentDialog() {
  const t = useT();
  const pending = useStore((s) => s.host?.pendingConsent ?? null);
  const ref = useRef<HTMLDialogElement>(null);
  const [seconds, setSeconds] = useState(45);

  useEffect(() => {
    const d = ref.current;
    if (!d) return;
    if (pending && !d.open) {
      setSeconds(pending.timeoutSecs || 45);
      d.showModal();
    } else if (!pending && d.open) {
      d.close();
    }
  }, [pending]);

  useEffect(() => {
    if (!pending) return;
    setSeconds(pending.timeoutSecs || 45);
    const timer = window.setInterval(() => {
      setSeconds((s) => (s > 0 ? s - 1 : 0));
    }, 1000);
    return () => window.clearInterval(timer);
  }, [pending?.id, pending?.timeoutSecs]);

  const answer = (allow: boolean, remember: boolean) => {
    if (!pending) return;
    void api.respondConsent?.(pending.id, allow, remember);
  };

  return (
    <dialog
      ref={ref}
      className="dialog consent-dialog"
      aria-labelledby="consent-title"
      aria-describedby="consent-body"
      onCancel={(e) => {
        e.preventDefault();
        answer(false, false);
      }}
      data-tauri-drag-region="false"
    >
      {pending && (
        <>
          <div className="dialog-icon">
            <IconKey size={22} />
          </div>
          <h1 id="consent-title" className="dialog-title">
            {t("consent.title")}
          </h1>
          <p id="consent-body" className="dialog-body">
            {t(pending.terminal ? "consent.bodyTerminal" : "consent.body", {
              name: pending.name,
            })}
          </p>
          <div className="consent-meta">
            <span className="badge">{t("consent.safety", { code: pending.safety })}</span>
            <span className="consent-countdown">{t("consent.countdown", { s: seconds })}</span>
          </div>
          <div className="dialog-actions consent-actions">
            <button type="button" className="danger-ghost" onClick={() => answer(false, false)}>
              <IconClose size={15} />
              <span>{t("consent.decline")}</span>
            </button>
            <button type="button" className="ghost-btn" onClick={() => answer(true, true)}>
              <span>{t("consent.acceptRemember")}</span>
            </button>
            <button type="button" className="primary-btn" autoFocus onClick={() => answer(true, false)}>
              <IconCheck size={15} />
              <span>{t("consent.acceptOnce")}</span>
            </button>
          </div>
        </>
      )}
    </dialog>
  );
}
