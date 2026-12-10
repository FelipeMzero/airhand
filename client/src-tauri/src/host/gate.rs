//! 被控端的端到端身份和授权（协议见 `airhand_proto::handshake`）：本机的身份密钥、配对码、配对过的控制端。
//!
//! * 都保存在 config.toml 里（`[host]`、`[[paired]]`，见 [`crate::config`]），身份密钥和配对码加密保存；
//! * 配对的规则（没配对过的都要配对码、连错几次暂停、换码之后旧握手作废）和 Android 共用，在
//!   [`airhand_link::host::pairing`]；这里只管保存到哪里、托盘里显示什么；
//! * 更换控制码时配对码也换一个、配对过的控制端全部忘掉（见 [`DesktopGate::reset`]）。

use std::future::Future;
use std::pin::Pin;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use airhand_link::host::{Admitted, Gate, Pairing, PairingState, PairingStore};
use airhand_link::secure::{
    CONSENT_TIMEOUT, ConsentOutcome, ConsentRequest, Identity, PairingAttempt, hex,
};
use airhand_proto::handshake::PublicKey;
use tokio::sync::oneshot;
use tracing::{info, warn};

use crate::config;
use crate::status::{IncomingWarning, PendingConsent, StatusHub};

/// Tempo do aviso exibido na tela da máquina controlada antes de a sessão remota começar.
pub const INCOMING_WARNING: Duration = Duration::from_secs(5);

struct PendingSlot {
    id: u64,
    tx: oneshot::Sender<ConsentOutcome>,
}

pub struct DesktopGate {
    identity: Identity,
    pairing: Pairing,
    hub: StatusHub,
    next_consent_id: AtomicU64,
    next_warning_id: AtomicU64,
    pending_consent: Mutex<Option<PendingSlot>>,
}

/// Mostra o aviso na tela da máquina controlada e o remove ao terminar (ou se a sessão for cancelada).
struct IncomingGuard {
    hub: StatusHub,
    id: u64,
}

impl IncomingGuard {
    fn show(hub: &StatusHub, id: u64, name: &str, safety: &str, terminal: bool) -> Self {
        let name = if name.trim().is_empty() {
            "Dispositivo remoto".to_string()
        } else {
            name.to_string()
        };
        hub.send_modify(|s| {
            s.host.incoming_warning = Some(IncomingWarning {
                id,
                name,
                terminal,
                safety: safety.to_string(),
                seconds: INCOMING_WARNING.as_secs() as u32,
                started_at: unix_millis(),
            });
        });
        Self {
            hub: hub.clone(),
            id,
        }
    }
}

impl Drop for IncomingGuard {
    fn drop(&mut self) {
        self.hub.send_modify(|s| {
            if s.host
                .incoming_warning
                .as_ref()
                .is_some_and(|w| w.id == self.id)
            {
                s.host.incoming_warning = None;
            }
        });
    }
}

fn unix_millis() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or_default()
}

/// 配对状态写进 config.toml，托盘里显示配对码、暂停了没有、配对过几个
struct ConfigStore(StatusHub);

impl PairingStore for ConfigStore {
    fn changed(&self, state: &PairingState) {
        if let Err(e) = config::save_pairing_state(state) {
            warn!("can't save the pairing state: {e:#}");
        }
        publish(&self.0, state);
    }
}

fn publish(hub: &StatusHub, state: &PairingState) {
    let pairing = Some(state.code.clone());
    let (locked, paired) = (state.locked, state.paired.len());
    hub.send_if_modified(|s| {
        let changed =
            s.host.pairing != pairing || s.host.pairing_locked != locked || s.host.paired != paired;
        s.host.pairing = pairing;
        s.host.pairing_locked = locked;
        s.host.paired = paired;
        changed
    });
}

impl DesktopGate {
    /// 读出 config.toml 里的身份、配对码、配对过的控制端；没有的生成并保存（写不进去的只在这次运行里有效）
    pub fn load(hub: StatusHub) -> Arc<Self> {
        let saved = config::host_security();
        let identity = match saved.key {
            Some(k) => Identity::from_private(k),
            None => {
                let id = Identity::generate();
                if let Err(e) = config::save_host_key(id.private()) {
                    warn!(
                        "can't save this computer's identity ({e:#}); controllers will see a new one after a restart"
                    );
                }
                info!(key = %hex(id.public()), "created this computer's end-to-end identity");
                id
            }
        };
        let pairing = Pairing::new(Some(saved.pairing), ConfigStore(hub.clone()));
        let state = pairing.state();
        info!(key = %hex(identity.public()), paired = state.paired.len(), "host identity loaded");
        publish(&hub, &state);
        Arc::new(Self {
            identity,
            pairing,
            hub,
            next_consent_id: AtomicU64::new(1),
            next_warning_id: AtomicU64::new(1),
            pending_consent: Mutex::new(None),
        })
    }

    /// 本机用户换一个配对码（托盘菜单）：暂停的配对也随之恢复。配对过的控制端不受影响
    pub fn new_pairing_code(&self) {
        self.pairing.new_code();
    }

    /// 忘掉所有配对过的控制端（托盘菜单）：它们下次要重新输入配对码
    pub fn forget_paired(&self) {
        self.pairing.forget();
    }

    /// 更换控制码：配对码也换一个，配对过的控制端全部忘掉
    pub fn reset(&self) {
        self.pairing.reset();
    }

    /// Responde a uma solicitação pendente de aceite interativo (enviada pela UI ou pipe IPC).
    pub fn respond_consent(&self, id: u64, allow: bool, remember: bool) {
        let slot = {
            let mut guard = self
                .pending_consent
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            if guard.as_ref().is_some_and(|s| s.id == id) {
                guard.take()
            } else {
                None
            }
        };
        if let Some(slot) = slot {
            let outcome = match (allow, remember) {
                (true, true) => ConsentOutcome::AllowAndRemember,
                (true, false) => ConsentOutcome::AllowOnce,
                (false, _) => ConsentOutcome::Denied,
            };
            let _ = slot.tx.send(outcome);
            self.hub.send_modify(|s| {
                if s.host.pending_consent.as_ref().is_some_and(|p| p.id == id) {
                    s.host.pending_consent = None;
                }
            });
        }
    }

    /// Aviso de conexão iminente na tela da máquina controlada: o usuário vê quem está
    /// conectando e a sessão só começa depois de [`INCOMING_WARNING`].
    pub async fn warn_incoming(&self, a: &Admitted) {
        let id = self.next_warning_id.fetch_add(1, Ordering::Relaxed);
        let _guard = IncomingGuard::show(&self.hub, id, &a.name, &a.safety, a.terminal);
        tokio::time::sleep(INCOMING_WARNING).await;
    }

    /// 会话已经通过认证并开始：只显示加密握手中确认过的名称。服务器的 Incoming 不发布到列表。
    pub fn admitted(&self, session_id: u64, ip: std::net::IpAddr, a: &Admitted) {
        self.hub.send_modify(|s| {
            s.host.controllers.push(crate::status::Controller {
                session_id,
                peer: airhand_proto::signal::Peer {
                    name: a.name.clone(),
                    ip,
                },
                safety: Some(a.safety.clone()),
                terminal: a.terminal,
            });
        });
    }
}

impl Gate for DesktopGate {
    fn identity(&self) -> Identity {
        self.identity.clone()
    }

    fn begin_pairing(&self) -> Option<Box<dyn PairingAttempt + '_>> {
        self.pairing.begin()
    }

    fn is_known(&self, key: &PublicKey) -> bool {
        self.pairing.is_known(key)
    }

    /// 远程终端：本机用户没关掉就提供（见 `host::terminal`）
    fn terminal(&self) -> bool {
        super::terminal::allowed()
    }

    /// Acesso não supervisionado via senha global do servidor (`unattended_access` em `config.toml`, padrão `true`).
    fn unattended_allowed(&self) -> bool {
        config::settings().unattended_access
    }

    fn remember_peer(&self, key: PublicKey, name: &str) {
        self.pairing.remember(key, name);
    }

    fn verify_local_unattended(&self, password: &str) -> bool {
        config::verify_local_unattended_password(password)
    }

    fn request_consent(
        &self,
        req: ConsentRequest,
    ) -> Pin<Box<dyn Future<Output = ConsentOutcome> + Send + '_>> {
        Box::pin(async move {
            if !config::allow_interactive_consent() {
                return ConsentOutcome::Unavailable;
            }
            let id = self.next_consent_id.fetch_add(1, Ordering::Relaxed);
            let (tx, rx) = oneshot::channel();
            {
                let mut guard = self
                    .pending_consent
                    .lock()
                    .unwrap_or_else(|e| e.into_inner());
                if guard.is_some() {
                    // Já existe uma solicitação aguardando resposta na tela.
                    return ConsentOutcome::Unavailable;
                }
                *guard = Some(PendingSlot { id, tx });
            }
            let pending = PendingConsent {
                id,
                name: if req.name.trim().is_empty() {
                    "Dispositivo remoto".to_string()
                } else {
                    req.name
                },
                os: req.os,
                safety: req.safety,
                terminal: req.terminal,
                timeout_secs: CONSENT_TIMEOUT.as_secs() as u32,
            };
            self.hub.send_modify(|s| {
                s.host.pending_consent = Some(pending);
            });

            struct Cleanup<'a> {
                gate: &'a DesktopGate,
                id: u64,
            }
            impl Drop for Cleanup<'_> {
                fn drop(&mut self) {
                    let mut guard = self
                        .gate
                        .pending_consent
                        .lock()
                        .unwrap_or_else(|e| e.into_inner());
                    if guard.as_ref().is_some_and(|s| s.id == self.id) {
                        guard.take();
                    }
                    self.gate.hub.send_modify(|s| {
                        if s.host
                            .pending_consent
                            .as_ref()
                            .is_some_and(|p| p.id == self.id)
                        {
                            s.host.pending_consent = None;
                        }
                    });
                }
            }
            let _cleanup = Cleanup { gate: self, id };

            match tokio::time::timeout(CONSENT_TIMEOUT, rx).await {
                Ok(Ok(outcome)) => outcome,
                Ok(Err(_)) => ConsentOutcome::Denied,
                Err(_) => ConsentOutcome::Timeout,
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use airhand_link::host::pairing::MAX_FAILURES;

    /// 名额被占满时，真的握手也被拒绝，控制端不会出现在托盘的列表里；名额放掉之后暂停配对，托盘里看得到
    #[tokio::test]
    async fn reserved_pairing_budget_rejects_a_real_handshake_without_publishing_a_controller() {
        use airhand_link::secure::{
            InitiatorParams, ResponderParams, controller_intro, initiate, respond,
        };
        let hub = crate::status::new_hub();
        let gate = DesktopGate::load(hub.clone());
        let reserved: Vec<_> = (0..MAX_FAILURES)
            .map(|_| gate.begin_pairing().unwrap())
            .collect();
        let code = reserved[0].code().to_string();
        assert_eq!(hub.borrow().host.pairing.as_deref(), Some(code.as_str()));
        let me = Identity::generate();
        let intro = controller_intro(
            "unverified",
            "test",
            Default::default(),
            false,
            Vec::new(),
            false,
        );
        let (a, b) = tokio::io::duplex(65536);
        let (mut ar, mut aw) = tokio::io::split(a);
        let (br, mut bw) = tokio::io::split(b);
        let (initiator, init) = initiate(InitiatorParams {
            code: 123456,
            me: &me,
            host_key: None,
            pairing: Some(&code),
            intro: &intro,
        })
        .unwrap();
        let (controller, host) = tokio::join!(
            initiator.finish(&mut ar, &mut aw),
            respond(
                &init,
                &mut bw,
                async { Ok(br) },
                ResponderParams {
                    code: 123456,
                    gate: &*gate,
                    unattended: false,
                }
            ),
        );
        let error = controller
            .err()
            .expect("a sixth concurrent attempt must be refused");
        assert_eq!(
            error.downcast_ref::<airhand_link::Problem>(),
            Some(&airhand_link::Problem::PairingUnavailable)
        );
        assert!(host.is_err());
        assert!(hub.borrow().host.controllers.is_empty());
        drop(reserved);
        assert!(hub.borrow().host.pairing_locked);
        gate.new_pairing_code();
        assert!(!hub.borrow().host.pairing_locked);
        assert_ne!(hub.borrow().host.pairing.as_deref(), Some(code.as_str()));
    }

    /// O aviso mostra quem está conectando e é removido quando a espera termina (ou é cancelada);
    /// um aviso mais novo não é apagado pelo mais antigo.
    #[test]
    fn the_incoming_warning_is_published_and_cleared() {
        let hub = crate::status::new_hub();
        let first = IncomingGuard::show(&hub, 1, "PC do suporte", "1234", false);
        let warning = hub.borrow().host.incoming_warning.clone().unwrap();
        assert_eq!(warning.id, 1);
        assert_eq!(warning.name, "PC do suporte");
        assert_eq!(warning.safety, "1234");
        assert_eq!(warning.seconds, INCOMING_WARNING.as_secs() as u32);
        assert!(!warning.terminal);
        assert!(warning.started_at > 0);

        let second = IncomingGuard::show(&hub, 2, "", "5678", true);
        assert_eq!(hub.borrow().host.incoming_warning.as_ref().unwrap().name, "Dispositivo remoto");
        drop(first);
        assert_eq!(hub.borrow().host.incoming_warning.as_ref().unwrap().id, 2);
        drop(second);
        assert!(hub.borrow().host.incoming_warning.is_none());
    }

    /// 托盘里的配对过几个跟着变；更换控制码时全部忘掉
    #[test]
    fn the_tray_follows_the_pairing_state() {
        let hub = crate::status::new_hub();
        let gate = DesktopGate::load(hub.clone());
        let key = *Identity::generate().public();
        assert!(gate.begin_pairing().unwrap().complete(key, "PC"));
        assert!(gate.is_known(&key));
        assert_eq!(hub.borrow().host.paired, 1);
        gate.reset();
        assert!(!gate.is_known(&key));
        assert_eq!(hub.borrow().host.paired, 0);
    }
}
