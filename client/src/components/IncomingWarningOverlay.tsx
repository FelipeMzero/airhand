// Aviso em tela cheia na máquina controlada: mostra quem está conectando e a contagem regressiva
// antes de a sessão remota começar. O host espera o mesmo tempo antes de enviar o Hello, então
// o aviso não é apenas informativo: a sessão realmente só começa depois da contagem.
import { useEffect, useState } from "react";
import { useT } from "../lib/i18n";
import { useStore } from "../lib/store";
import { IconMonitor, IconShieldCheck, IconTerminal } from "./Icons";

export function IncomingWarningOverlay() {
  const t = useT();
  const warning = useStore((s) => s.host?.incomingWarning ?? null);
  const [now, setNow] = useState(() => Date.now());

  useEffect(() => {
    if (!warning) return;
    setNow(Date.now());
    const timer = window.setInterval(() => setNow(Date.now()), 200);
    return () => window.clearInterval(timer);
  }, [warning?.id]);

  if (!warning) return null;
  const total = Math.max(1, warning.seconds);
  const remaining = Math.max(0, Math.ceil((warning.startedAt + total * 1000 - now) / 1000));
  if (remaining <= 0) return null;

  const Icon = warning.terminal ? IconTerminal : IconMonitor;
  return (
    <div
      className="incoming-overlay"
      role="alertdialog"
      aria-modal="true"
      aria-live="assertive"
      aria-labelledby="incoming-title"
    >
      <div className="incoming-card">
        <div className="incoming-kicker">
          <IconShieldCheck size={16} />
          <span>{t("incoming.kicker")}</span>
        </div>
        <div className="incoming-icon">
          <Icon size={30} />
        </div>
        <h1 id="incoming-title" className="incoming-title">
          {t(warning.terminal ? "incoming.titleTerminal" : "incoming.title")}
        </h1>
        <p className="incoming-body">
          {t(warning.terminal ? "incoming.bodyTerminal" : "incoming.body", { name: warning.name })}
        </p>
        <div className="incoming-count" aria-live="polite">
          {remaining}
        </div>
        <div className="incoming-countdown">{t("incoming.countdown", { s: remaining })}</div>
        <div className="incoming-bar" aria-hidden="true">
          <span style={{ width: `${Math.min(100, Math.max(0, (remaining / total) * 100))}%` }} />
        </div>
        {warning.safety && (
          <div className="incoming-safety">{t("incoming.safety", { code: warning.safety })}</div>
        )}
        <p className="incoming-hint">{t("incoming.hint")}</p>
      </div>
    </div>
  );
}
