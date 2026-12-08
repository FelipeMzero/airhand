//! Transporte QUIC direto em LAN (sem servidor relay), reutilizando o mesmo handshake Noise E2E
//! e os mesmos fluxos de sessão (`HostStreams` / `ControllerSession`).

use std::future::Future;
use std::net::{Ipv4Addr, SocketAddr};
use std::sync::Arc;
use std::time::Duration;

use airhand_proto::minicbor::{self, Decode, Encode};
use airhand_proto::session::ByeReason;
use airhand_proto::signal::Peer;
use anyhow::{Context, Result, anyhow};
use quinn::crypto::rustls::{QuicClientConfig, QuicServerConfig};
use quinn::{ClientConfig, Connection, Endpoint, ServerConfig, TransportConfig, VarInt};
use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::crypto::CryptoProvider;
use rustls::pki_types::{CertificateDer, PrivatePkcs8KeyDer, ServerName, UnixTime};
use rustls::{DigitallySignedStruct, SignatureScheme};
use tokio::sync::watch;
use tracing::{debug, info, warn};

use crate::host::Incoming;
use crate::lanes::Router;
use crate::wire::{read_msg, write_msg};

/// Porta UDP/QUIC padrão para conexões diretas LAN (sem servidor relay).
pub const DIRECT_PORT: u16 = 4435;

const LAN_ALPN: &[u8] = b"iremote-lan/1";
const LAN_SERVER_NAME: &str = "iremote-lan";
const MAX_BOOTSTRAP_MSG: usize = 32 * 1024;
const BOOTSTRAP_TIMEOUT: Duration = Duration::from_secs(6);

#[derive(Encode, Decode, Debug, Clone)]
#[cbor(map)]
struct DirectInit {
    #[cbor(n(0), with = "minicbor::bytes")]
    init: Vec<u8>,
    #[n(1)]
    code: u32,
    #[n(2)]
    controller_name: String,
}

/// Resposta inicial do host LAN direto antes do handshake Noise E2E no canal de controle.
#[derive(Encode, Decode, Debug, Clone)]
#[cbor(map)]
pub struct DirectGrant {
    #[n(0)]
    pub session_id: u64,
    #[n(1)]
    pub host_name: String,
    #[n(2)]
    pub host_os: String,
    #[n(3)]
    pub code: u32,
}

fn provider() -> Arc<CryptoProvider> {
    Arc::new(rustls::crypto::ring::default_provider())
}

fn transport_config() -> TransportConfig {
    let mut t = TransportConfig::default();
    // 1 stream bidirecional para o bootstrap inicial; streams de sessão são unidirecionais.
    t.max_concurrent_bidi_streams(VarInt::from_u32(4));
    t.max_concurrent_uni_streams(VarInt::from_u32(256));
    t.max_idle_timeout(Some(Duration::from_secs(30).try_into().unwrap()));
    t.keep_alive_interval(Some(Duration::from_secs(2)));
    // LAN tem baixa latência: RTT inicial de 10 ms acelera startup de vídeo e controle.
    t.initial_rtt(Duration::from_millis(10));
    t.stream_receive_window(VarInt::from_u32(16 * 1024 * 1024));
    t.receive_window(VarInt::from_u32(64 * 1024 * 1024));
    t.send_window(64 * 1024 * 1024);
    t.datagram_send_buffer_size(crate::net::DATAGRAM_SEND_BUFFER);
    t.congestion_controller_factory(Arc::new(quinn::congestion::BbrConfig::default()));
    t
}

fn server_config() -> Result<ServerConfig> {
    let ck = rcgen::generate_simple_self_signed(vec![LAN_SERVER_NAME.to_string()])
        .map_err(|e| anyhow!("can't generate LAN QUIC certificate: {e}"))?;
    let der = ck.cert.der().clone();
    let key = PrivatePkcs8KeyDer::from(ck.signing_key.serialize_der());
    let mut tls = rustls::ServerConfig::builder_with_provider(provider())
        .with_protocol_versions(&[&rustls::version::TLS13])?
        .with_no_client_auth()
        .with_single_cert(vec![der], key.into())
        .context("bad LAN QUIC certificate")?;
    tls.alpn_protocols = vec![LAN_ALPN.to_vec()];
    tls.max_early_data_size = 0;
    let mut cfg = ServerConfig::with_crypto(Arc::new(QuicServerConfig::try_from(tls)?));
    cfg.transport_config(Arc::new(transport_config()));
    Ok(cfg)
}

/// No transporte LAN direto, a identidade e criptografia ponta a ponta são garantidas pela camada
/// Noise (`Noise_IK` / `Noise_XX` / `Noise_XXpsk3` + SPAKE2), de modo que o TLS do QUIC atua apenas
/// como camada de transporte.
#[derive(Debug)]
struct AnyLanServer(Arc<CryptoProvider>);

impl ServerCertVerifier for AnyLanServer {
    fn verify_server_cert(
        &self,
        _end_entity: &CertificateDer<'_>,
        _intermediates: &[CertificateDer<'_>],
        _server_name: &ServerName<'_>,
        _ocsp_response: &[u8],
        _now: UnixTime,
    ) -> Result<ServerCertVerified, rustls::Error> {
        Ok(ServerCertVerified::assertion())
    }

    fn verify_tls12_signature(
        &self,
        _: &[u8],
        _: &CertificateDer<'_>,
        _: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        Err(rustls::Error::General("TLS 1.2 isn't used".into()))
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls13_signature(
            message,
            cert,
            dss,
            &self.0.signature_verification_algorithms,
        )
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.0.signature_verification_algorithms.supported_schemes()
    }
}

fn client_config() -> Result<ClientConfig> {
    let prov = provider();
    let mut tls = rustls::ClientConfig::builder_with_provider(prov.clone())
        .with_protocol_versions(&[&rustls::version::TLS13])?
        .dangerous()
        .with_custom_certificate_verifier(Arc::new(AnyLanServer(prov)))
        .with_no_client_auth();
    tls.alpn_protocols = vec![LAN_ALPN.to_vec()];
    let mut cfg = ClientConfig::new(Arc::new(QuicClientConfig::try_from(tls)?));
    cfg.transport_config(Arc::new(transport_config()));
    Ok(cfg)
}

/// Servidor QUIC direto em LAN no host.
pub struct LanServer {
    endpoint: Endpoint,
    port: u16,
}

impl LanServer {
    /// Abre o servidor QUIC LAN na porta preferida (`DIRECT_PORT`), com fallback para porta efêmera
    /// (necessário em Windows Server RDS com várias sessões simultâneas na mesma máquina).
    pub fn bind(preferred_port: u16) -> Result<Self> {
        let cfg = server_config()?;
        let endpoint = match Self::bind_port(cfg.clone(), preferred_port) {
            Ok(ep) => ep,
            Err(_) if preferred_port != 0 => Self::bind_port(cfg, 0)?,
            Err(e) => return Err(e),
        };
        let port = endpoint.local_addr()?.port();
        info!(port, "LAN direct QUIC listener ready");
        Ok(Self { endpoint, port })
    }

    fn bind_port(cfg: ServerConfig, port: u16) -> Result<Endpoint> {
        let addr = SocketAddr::from((Ipv4Addr::UNSPECIFIED, port));
        let socket = crate::udp::bind(addr, false)?;
        let ep = Endpoint::new(
            quinn::EndpointConfig::default(),
            Some(cfg),
            socket,
            Arc::new(quinn::TokioRuntime),
        )?;
        Ok(ep)
    }

    pub fn local_port(&self) -> u16 {
        self.port
    }

    /// Aceita conexões diretas LAN e despacha cada uma pelo mesmo callback `session(Incoming)` usado pelo relay.
    pub async fn run<S, F>(
        self,
        meta_fn: Arc<dyn Fn() -> (String, String, u32) + Send + Sync>,
        kick: watch::Receiver<ByeReason>,
        session: S,
    ) where
        S: Fn(Incoming) -> F + Send + Sync + 'static,
        F: Future<Output = ()> + Send + 'static,
    {
        let session = Arc::new(session);
        while let Some(connecting) = self.endpoint.accept().await {
            let meta_fn = meta_fn.clone();
            let kick = kick.clone();
            let session = session.clone();
            tokio::spawn(async move {
                let conn = match tokio::time::timeout(BOOTSTRAP_TIMEOUT, connecting).await {
                    Ok(Ok(c)) => c,
                    Ok(Err(e)) => {
                        debug!("LAN QUIC handshake failed: {e}");
                        return;
                    }
                    Err(_) => return,
                };
                let (mut send, mut recv) =
                    match tokio::time::timeout(BOOTSTRAP_TIMEOUT, conn.accept_bi()).await {
                        Ok(Ok(s)) => s,
                        _ => return,
                    };
                let mut buf = Vec::new();
                let req = match tokio::time::timeout(
                    BOOTSTRAP_TIMEOUT,
                    read_msg::<_, DirectInit>(&mut recv, MAX_BOOTSTRAP_MSG, &mut buf),
                )
                .await
                {
                    Ok(Ok(Some(r))) => r,
                    _ => return,
                };
                let (host_name, host_os, host_code) = meta_fn();
                let session_id = 1u64;
                // Usa o código enviado pelo controlador se o host não tiver código de servidor ainda (0),
                // garantindo que o SPAKE2 de pareamento use o mesmo código dos dois lados.
                let effective_code = if host_code != 0 { host_code } else { req.code };
                let grant = DirectGrant {
                    session_id,
                    host_name,
                    host_os,
                    code: effective_code,
                };
                if write_msg(&mut send, &grant).await.is_err() {
                    return;
                }
                let _ = send.finish();

                let (router, _router_task) = Router::start(&conn);
                let peer = Peer {
                    name: req.controller_name,
                    ip: conn.remote_address().ip().to_canonical(),
                };
                let incoming = Incoming {
                    conn,
                    router,
                    session_id,
                    init: req.init,
                    code: effective_code,
                    peer,
                    kick,
                    direct: None,
                    file_limit: None,
                    unattended: false,
                };
                session(incoming).await;
            });
        }
        warn!("LAN direct QUIC listener stopped");
    }
}

/// Abre uma conexão QUIC direta para um host na LAN (sem passar pelo servidor relay).
pub async fn connect_direct_quic(
    addr: SocketAddr,
    init: Vec<u8>,
    code: u32,
    controller_name: &str,
) -> Result<(
    Endpoint,
    Connection,
    Arc<Router>,
    crate::tasks::OwnedTask<()>,
    DirectGrant,
)> {
    let bind_addr = SocketAddr::from((Ipv4Addr::UNSPECIFIED, 0));
    let socket = crate::udp::bind(bind_addr, false)?;
    let endpoint = Endpoint::new(
        quinn::EndpointConfig::default(),
        None,
        socket,
        Arc::new(quinn::TokioRuntime),
    )?;
    let cfg = client_config()?;
    let connecting = endpoint
        .connect_with(cfg, addr, LAN_SERVER_NAME)
        .map_err(|e| anyhow!("can't connect directly to {addr}: {e}"))?;
    let conn = tokio::time::timeout(BOOTSTRAP_TIMEOUT, connecting)
        .await
        .context("direct LAN connection timed out")?
        .with_context(|| format!("direct LAN connection to {addr} failed"))?;
    let (mut send, mut recv) = conn
        .open_bi()
        .await
        .context("failed to open LAN bootstrap stream")?;
    let req = DirectInit {
        init,
        code,
        controller_name: controller_name.to_string(),
    };
    write_msg(&mut send, &req).await?;
    let _ = send.finish();
    let mut buf = Vec::new();
    let grant = tokio::time::timeout(
        BOOTSTRAP_TIMEOUT,
        read_msg::<_, DirectGrant>(&mut recv, MAX_BOOTSTRAP_MSG, &mut buf),
    )
    .await
    .context("direct LAN host did not answer bootstrap")??
    .ok_or_else(|| anyhow!("direct LAN host closed bootstrap stream"))?;
    let (router, router_task) = Router::start(&conn);
    Ok((endpoint, conn, router, router_task, grant))
}
