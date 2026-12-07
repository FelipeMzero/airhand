//! Pure-Rust LDAPv3 / Active Directory client for iRemote.
//!
//! Supports:
//! * Simple Bind authentication against Windows Server Active Directory (`ldap://` and `ldaps://`)
//! * Optional AD group membership authorization (`AIRHAND_LDAP_ALLOWED_GROUP`)
//! * Cached Active Directory computer & user directory sync (`displayName`, `department`, `dNSHostName`,
//!   `description`, OU) so remote stations can be searched by real person name, department, FQDN or description.

pub mod ber;

use std::collections::HashMap;
use std::fmt;
use std::path::PathBuf;
use std::pin::Pin;
use std::sync::{Arc, RwLock};
use std::task::{Context as TaskContext, Poll};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, anyhow, bail};
use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::crypto::{
    WebPkiSupportedAlgorithms, verify_tls12_signature, verify_tls13_signature,
};
use rustls::pki_types::pem::PemObject;
use rustls::pki_types::{CertificateDer, ServerName, UnixTime};
use rustls::{ClientConfig, DigitallySignedStruct, RootCertStore, SignatureScheme};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, ReadBuf};
use tokio::net::TcpStream;
use tokio_rustls::TlsConnector;
use tracing::{info, warn};

use crate::ber::{
    APP_BIND_REQUEST, APP_BIND_RESPONSE, APP_SEARCH_REQUEST, APP_SEARCH_RESULT_DONE,
    APP_SEARCH_RESULT_ENTRY, APP_SEARCH_RESULT_REF, APP_UNBIND_REQUEST, BerReader, Filter,
    OID_MATCHING_RULE_IN_CHAIN, TAG_CONTROLS, TAG_SEQUENCE, TAG_SET, encode_bool,
    encode_constructed, encode_enum, encode_int, encode_octet_string,
    encode_paged_results_controls, encode_sequence, encode_tlv, parse_paged_results_cookie,
};

const MAX_LDAP_MESSAGE: usize = 8 * 1024 * 1024;
const DEFAULT_SYNC_INTERVAL: Duration = Duration::from_secs(300);
const DEFAULT_PAGE_SIZE: i64 = 500;
const MAX_SYNC_PAGES: usize = 40;

/// Active Directory / LDAP connection settings read from environment variables.
#[derive(Clone)]
pub struct LdapConfig {
    /// e.g. `ldap://10.172.2.10:389` or `ldaps://dc01.empresa.local:636`
    pub url: String,
    /// e.g. `DC=empresa,DC=local`
    pub base_dn: String,
    /// Admin / service account DN or UPN (`EMCNET\Administrator` or `admin@empresa.local`)
    pub bind_dn: String,
    /// Admin / service account password
    pub bind_password: String,
    /// Default domain (`EMCNET` or `empresa.local`) used to qualify short usernames
    pub domain: Option<String>,
    /// Optional AD group name or full DN required to authorize access (`TI-Suporte`, `Domain Admins`, ...)
    pub allowed_group: Option<String>,
    /// Optional PEM file with internal CA certificate(s) for LDAPS verification
    pub ca_cert: Option<PathBuf>,
    /// Skip TLS certificate verification for internal self-signed LDAPS servers
    pub insecure_tls: bool,
    /// Network timeout per LDAP operation
    pub timeout: Duration,
}

impl fmt::Debug for LdapConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("LdapConfig")
            .field("url", &self.url)
            .field("base_dn", &self.base_dn)
            .field("bind_dn", &self.bind_dn)
            .field(
                "bind_password",
                if self.bind_password.is_empty() {
                    &""
                } else {
                    &"<redacted>"
                },
            )
            .field("domain", &self.domain)
            .field("allowed_group", &self.allowed_group)
            .field("ca_cert", &self.ca_cert)
            .field("insecure_tls", &self.insecure_tls)
            .field("timeout", &self.timeout)
            .finish()
    }
}

impl LdapConfig {
    /// Load LDAP configuration from `IREMOTE_LDAP_*` (preferred) or `AIRHAND_LDAP_*` environment variables.
    /// Returns `None` when `IREMOTE_LDAP_URL` / `AIRHAND_LDAP_URL` is unset or empty.
    pub fn from_env() -> Option<Self> {
        let env_non_empty = |suffix: &str| {
            let iremote = format!("IREMOTE_LDAP_{suffix}");
            let airhand = format!("AIRHAND_LDAP_{suffix}");
            std::env::var(&iremote)
                .ok()
                .or_else(|| std::env::var(&airhand).ok())
                .map(|v| v.trim().to_string())
                .filter(|v| !v.is_empty())
        };
        let url = env_non_empty("URL")?;
        let base_dn = env_non_empty("BASE_DN").unwrap_or_default();
        let bind_dn = env_non_empty("BIND_DN").unwrap_or_default();
        let bind_password = std::env::var("IREMOTE_LDAP_BIND_PASSWORD")
            .ok()
            .filter(|v| !v.is_empty())
            .or_else(|| std::env::var("AIRHAND_LDAP_BIND_PASSWORD").ok())
            .unwrap_or_default();
        let domain = env_non_empty("DOMAIN");
        let allowed_group = env_non_empty("ALLOWED_GROUP");
        let ca_cert = env_non_empty("CA_CERT").map(PathBuf::from);
        let insecure_tls = env_non_empty("INSECURE_TLS")
            .map(|v| matches!(v.to_ascii_lowercase().as_str(), "1" | "true" | "yes" | "on"))
            .unwrap_or(false);
        let timeout_secs = env_non_empty("TIMEOUT_SECS")
            .and_then(|v| v.parse::<u64>().ok())
            .unwrap_or(8)
            .clamp(2, 60);
        Some(Self {
            url,
            base_dn,
            bind_dn,
            bind_password,
            domain,
            allowed_group,
            ca_cert,
            insecure_tls,
            timeout: Duration::from_secs(timeout_secs),
        })
    }

    /// Qualify a raw login username using `domain` when no domain/DN is provided.
    pub fn qualify_username(&self, raw: &str) -> String {
        let trimmed = raw.trim();
        if trimmed.contains('\\') || trimmed.contains('@') || trimmed.contains('=') {
            return trimmed.to_string();
        }
        match &self.domain {
            Some(dom) if dom.contains('.') => format!("{trimmed}@{dom}"),
            Some(dom) => format!("{dom}\\{trimmed}"),
            None => trimmed.to_string(),
        }
    }

    /// Extract the bare `sAMAccountName` from `DOMAIN\user`, `user@domain`, or `user`.
    pub fn short_username(raw: &str) -> String {
        let trimmed = raw.trim();
        let without_bs = trimmed.rsplit('\\').next().unwrap_or(trimmed);
        without_bs.split('@').next().unwrap_or(without_bs).to_string()
    }
}

/// Authenticated Active Directory user returned after successful LDAP Bind + group check.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuthenticatedUser {
    pub username: String,
    pub display_name: String,
    pub department: String,
    pub dn: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AdComputer {
    pub name: String,
    pub dns_name: String,
    pub description: String,
    pub os: String,
    pub ou: String,
    pub dn: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AdUser {
    pub sam: String,
    pub display_name: String,
    pub upn: String,
    pub department: String,
    pub title: String,
}

/// Enriched metadata resolved from Active Directory for a live host/station.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AdEnrichment {
    pub display_name: String,
    pub department: String,
    pub ou: String,
    pub dns_name: String,
    pub description: String,
    pub os: String,
    pub title: String,
}

/// In-memory snapshot of Active Directory computers & users for O(1) lock-free search enrichment.
#[derive(Debug, Clone, Default)]
pub struct AdSnapshot {
    pub computers_by_name: HashMap<String, Arc<AdComputer>>,
    pub users_by_sam: HashMap<String, Arc<AdUser>>,
    pub computer_count: usize,
    pub user_count: usize,
}

impl AdSnapshot {
    /// Resolve AD display name, department/OU, FQDN, OS, title, and computer description for a registered host.
    pub fn enrich(&self, hostname: &str, username: &str) -> AdEnrichment {
        let mut out = AdEnrichment::default();
        let host_key = hostname.trim().to_ascii_lowercase();
        let short_host = host_key.split('.').next().unwrap_or(&host_key);
        if let Some(comp) = self
            .computers_by_name
            .get(&host_key)
            .or_else(|| self.computers_by_name.get(short_host))
        {
            out.dns_name = comp.dns_name.clone();
            out.description = comp.description.clone();
            out.os = comp.os.clone();
            if !comp.ou.is_empty() {
                out.ou = comp.ou.clone();
                out.department = comp.ou.clone();
            }
        }
        let raw_user = username.trim().to_ascii_lowercase();
        let sam = LdapConfig::short_username(username).to_ascii_lowercase();
        let found_user = (!raw_user.is_empty())
            .then(|| self.users_by_sam.get(&raw_user))
            .flatten()
            .or_else(|| (!sam.is_empty()).then(|| self.users_by_sam.get(&sam)).flatten());
        if let Some(user) = found_user {
            if !user.display_name.is_empty() {
                out.display_name = user.display_name.clone();
            }
            if !user.department.is_empty() {
                out.department = user.department.clone();
            }
            if !user.title.is_empty() {
                out.title = user.title.clone();
            }
        }
        if out.display_name.is_empty() && !out.description.is_empty() {
            out.display_name = out.description.clone();
        }
        out
    }
}

/// Thread-safe Active Directory client + cached directory snapshot.
#[derive(Clone)]
pub struct LdapService {
    config: Arc<LdapConfig>,
    snapshot: Arc<RwLock<Arc<AdSnapshot>>>,
}

impl LdapService {
    pub fn new(config: LdapConfig) -> Self {
        Self {
            config: Arc::new(config),
            snapshot: Arc::new(RwLock::new(Arc::new(AdSnapshot::default()))),
        }
    }

    pub fn config(&self) -> &LdapConfig {
        &self.config
    }

    pub fn snapshot(&self) -> Arc<AdSnapshot> {
        Arc::clone(&self.snapshot.read().unwrap_or_else(|e| e.into_inner()))
    }

    /// Spawn a background task that immediately syncs AD computers/users and refreshes every 5 min.
    pub fn spawn_sync(&self) -> tokio::task::JoinHandle<()> {
        let svc = self.clone();
        tokio::spawn(async move {
            let mut tick = tokio::time::interval(DEFAULT_SYNC_INTERVAL);
            tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
            loop {
                tick.tick().await;
                if svc.config.base_dn.is_empty() || svc.config.bind_dn.is_empty() {
                    continue;
                }
                match svc.sync_now().await {
                    Ok((c, u)) => {
                        info!(
                            url = %svc.config.url,
                            computers = c,
                            users = u,
                            "Active Directory directory sync completed"
                        );
                    }
                    Err(e) => {
                        warn!(
                            url = %svc.config.url,
                            "Active Directory sync failed (keeping cached entries): {e:#}"
                        );
                    }
                }
            }
        })
    }

    /// Immediately synchronize computers and users from Active Directory into the local cache.
    pub async fn sync_now(&self) -> Result<(usize, usize)> {
        let snap = Arc::new(fetch_ad_snapshot(&self.config).await?);
        let counts = (snap.computer_count, snap.user_count);
        *self.snapshot.write().unwrap_or_else(|e| e.into_inner()) = snap;
        Ok(counts)
    }

    /// Authenticate a user via LDAP Simple Bind and enforce optional `allowed_group`.
    pub async fn authenticate(
        &self,
        username: &str,
        password: &str,
    ) -> Result<AuthenticatedUser> {
        authenticate_user(&self.config, username, password).await
    }
}

/// Extract the nearest `OU=...` segment from an LDAP distinguishedName (respecting RFC 4514 escapes).
pub fn extract_ou(dn: &str) -> String {
    let mut part = String::new();
    let mut escaped = false;
    let mut parts = Vec::new();
    for ch in dn.chars() {
        if escaped {
            part.push(ch);
            escaped = false;
        } else if ch == '\\' {
            escaped = true;
        } else if ch == ',' {
            parts.push(std::mem::take(&mut part));
        } else {
            part.push(ch);
        }
    }
    if !part.is_empty() {
        parts.push(part);
    }
    for p in parts {
        let p = p.trim();
        if let Some((k, v)) = p.split_once('=')
            && k.trim().eq_ignore_ascii_case("ou")
        {
            return v.trim().to_string();
        }
    }
    String::new()
}

/// Check if an AD `memberOf` list satisfies `allowed_group` (matches full DN or `CN=<group>,...`).
pub fn matches_allowed_group(member_of: &[String], allowed_group: &str) -> bool {
    let want = allowed_group.trim().to_ascii_lowercase();
    if want.is_empty() {
        return true;
    }
    let cn_prefix = format!("cn={want},");
    member_of.iter().any(|dn| {
        let low = dn.trim().to_ascii_lowercase();
        low == want || low.starts_with(&cn_prefix) || low == format!("cn={want}")
    })
}

// ───────────────────────────── Transport (TCP / LDAPS) ─────────────────────────────

enum LdapStream {
    Plain(TcpStream),
    Tls(Box<tokio_rustls::client::TlsStream<TcpStream>>),
}

impl AsyncRead for LdapStream {
    fn poll_read(
        self: Pin<&mut Self>,
        cx: &mut TaskContext<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<std::io::Result<()>> {
        match self.get_mut() {
            LdapStream::Plain(s) => Pin::new(s).poll_read(cx, buf),
            LdapStream::Tls(s) => Pin::new(s.as_mut()).poll_read(cx, buf),
        }
    }
}

impl AsyncWrite for LdapStream {
    fn poll_write(
        self: Pin<&mut Self>,
        cx: &mut TaskContext<'_>,
        buf: &[u8],
    ) -> Poll<std::io::Result<usize>> {
        match self.get_mut() {
            LdapStream::Plain(s) => Pin::new(s).poll_write(cx, buf),
            LdapStream::Tls(s) => Pin::new(s.as_mut()).poll_write(cx, buf),
        }
    }

    fn poll_flush(self: Pin<&mut Self>, cx: &mut TaskContext<'_>) -> Poll<std::io::Result<()>> {
        match self.get_mut() {
            LdapStream::Plain(s) => Pin::new(s).poll_flush(cx),
            LdapStream::Tls(s) => Pin::new(s.as_mut()).poll_flush(cx),
        }
    }

    fn poll_shutdown(self: Pin<&mut Self>, cx: &mut TaskContext<'_>) -> Poll<std::io::Result<()>> {
        match self.get_mut() {
            LdapStream::Plain(s) => Pin::new(s).poll_shutdown(cx),
            LdapStream::Tls(s) => Pin::new(s.as_mut()).poll_shutdown(cx),
        }
    }
}

/// Skips certificate chain validation (for self-signed internal AD certs) while still
/// verifying TLS 1.2 / 1.3 handshake signatures against the presented certificate's public key.
#[derive(Debug)]
struct InsecureVerifier {
    algs: WebPkiSupportedAlgorithms,
}

impl InsecureVerifier {
    fn new() -> Self {
        Self {
            algs: rustls::crypto::ring::default_provider().signature_verification_algorithms,
        }
    }
}

impl ServerCertVerifier for InsecureVerifier {
    fn verify_server_cert(
        &self,
        _end_entity: &CertificateDer<'_>,
        _intermediates: &[CertificateDer<'_>],
        _server_name: &ServerName<'_>,
        _ocsp_response: &[u8],
        _now: UnixTime,
    ) -> std::result::Result<ServerCertVerified, rustls::Error> {
        Ok(ServerCertVerified::assertion())
    }

    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> std::result::Result<HandshakeSignatureValid, rustls::Error> {
        verify_tls12_signature(message, cert, dss, &self.algs)
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> std::result::Result<HandshakeSignatureValid, rustls::Error> {
        verify_tls13_signature(message, cert, dss, &self.algs)
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.algs.supported_schemes()
    }
}

fn build_root_store(ca_cert: Option<&PathBuf>) -> Result<RootCertStore> {
    let mut roots = RootCertStore::empty();
    let native = rustls_native_certs::load_native_certs();
    for cert in native.certs {
        let _ = roots.add(cert);
    }
    if let Some(path) = ca_cert {
        let pem = std::fs::read(path)
            .with_context(|| format!("failed to read LDAP CA cert {}", path.display()))?;
        let mut added = 0usize;
        for cert in CertificateDer::pem_slice_iter(&pem) {
            let cert = cert.with_context(|| {
                format!("invalid PEM certificate in LDAP CA cert {}", path.display())
            })?;
            roots
                .add(cert)
                .with_context(|| format!("failed to add LDAP CA cert {}", path.display()))?;
            added += 1;
        }
        if added == 0 {
            bail!("no PEM certificates found in {}", path.display());
        }
    }
    Ok(roots)
}

fn parse_ldap_url(url: &str) -> Result<(bool, String, u16)> {
    let trimmed = url.trim();
    let (tls, rest) = if let Some(r) = trimmed.strip_prefix("ldaps://") {
        (true, r)
    } else if let Some(r) = trimmed.strip_prefix("ldap://") {
        (false, r)
    } else if trimmed.contains("://") {
        bail!("unsupported LDAP URL scheme in {url:?} (use ldap:// or ldaps://)");
    } else {
        (false, trimmed)
    };
    let authority = rest.split(['/', '?']).next().unwrap_or("").trim();
    if authority.is_empty() {
        bail!("empty LDAP host in URL {url:?}");
    }
    let default_port = if tls { 636 } else { 389 };
    if authority.starts_with('[') {
        if let Some((h, p)) = authority.rsplit_once("]:") {
            let host = h.trim_start_matches('[').to_string();
            let port: u16 = p.parse().context("invalid LDAP port")?;
            if host.is_empty() || port == 0 {
                bail!("invalid LDAP IPv6 host/port in {url:?}");
            }
            return Ok((tls, host, port));
        }
        let host = authority.trim_matches(&['[', ']'][..]).to_string();
        if host.is_empty() {
            bail!("empty LDAP IPv6 host in {url:?}");
        }
        return Ok((tls, host, default_port));
    }
    if let Some((h, p)) = authority.rsplit_once(':')
        && let Ok(port) = p.parse::<u16>()
    {
        if h.is_empty() || port == 0 {
            bail!("invalid LDAP host/port in {url:?}");
        }
        return Ok((tls, h.to_string(), port));
    }
    Ok((tls, authority.to_string(), default_port))
}

struct LdapConn {
    stream: LdapStream,
    next_id: i64,
    timeout: Duration,
}

impl LdapConn {
    async fn connect(cfg: &LdapConfig) -> Result<Self> {
        let (tls, host, port) = parse_ldap_url(&cfg.url)?;
        let tcp = tokio::time::timeout(cfg.timeout, TcpStream::connect((host.as_str(), port)))
            .await
            .context("LDAP TCP connect timed out")?
            .with_context(|| format!("LDAP connect failed ({host}:{port})"))?;
        let _ = tcp.set_nodelay(true);
        let stream = if tls {
            let mut tls_cfg = if cfg.insecure_tls {
                ClientConfig::builder_with_provider(Arc::new(rustls::crypto::ring::default_provider()))
                    .with_safe_default_protocol_versions()?
                    .dangerous()
                    .with_custom_certificate_verifier(Arc::new(InsecureVerifier::new()))
                    .with_no_client_auth()
            } else {
                let roots = build_root_store(cfg.ca_cert.as_ref())?;
                ClientConfig::builder_with_provider(Arc::new(rustls::crypto::ring::default_provider()))
                    .with_safe_default_protocol_versions()?
                    .with_root_certificates(roots)
                    .with_no_client_auth()
            };
            tls_cfg.alpn_protocols = Vec::new();
            let connector = TlsConnector::from(Arc::new(tls_cfg));
            let sni = ServerName::try_from(host.clone())
                .map_err(|_| anyhow!("invalid LDAPS hostname {host:?}"))?;
            let tls_stream = tokio::time::timeout(cfg.timeout, connector.connect(sni, tcp))
                .await
                .context("LDAPS handshake timed out")?
                .context("LDAPS TLS handshake failed (set AIRHAND_LDAP_CA_CERT=/path/to/ca.pem or AIRHAND_LDAP_INSECURE_TLS=true for self-signed AD certs)")?;
            LdapStream::Tls(Box::new(tls_stream))
        } else {
            LdapStream::Plain(tcp)
        };
        Ok(Self {
            stream,
            next_id: 1,
            timeout: cfg.timeout,
        })
    }

    fn alloc_id(&mut self) -> i64 {
        let id = self.next_id;
        self.next_id += 1;
        id
    }

    async fn send_msg(&mut self, msg_id: i64, op: Vec<u8>) -> Result<()> {
        self.send_msg_with_controls(msg_id, op, None).await
    }

    async fn send_msg_with_controls(
        &mut self,
        msg_id: i64,
        op: Vec<u8>,
        controls: Option<Vec<u8>>,
    ) -> Result<()> {
        let mut items = vec![encode_int(msg_id), op];
        if let Some(ctrl) = controls {
            items.push(ctrl);
        }
        let pkt = encode_sequence(&items);
        tokio::time::timeout(self.timeout, self.stream.write_all(&pkt))
            .await
            .context("LDAP write timed out")?
            .context("LDAP write failed")?;
        tokio::time::timeout(self.timeout, self.stream.flush())
            .await
            .context("LDAP flush timed out")?
            .context("LDAP flush failed")?;
        Ok(())
    }

    async fn read_msg_until(
        &mut self,
        deadline: Instant,
    ) -> Result<(i64, u8, Vec<u8>, Option<Vec<u8>>)> {
        let remaining = deadline
            .checked_duration_since(Instant::now())
            .ok_or_else(|| anyhow!("LDAP operation timed out"))?;
        let wait = remaining.min(self.timeout);
        let fut = async {
            let mut header = [0u8; 2];
            self.stream.read_exact(&mut header).await?;
            if header[0] != TAG_SEQUENCE {
                bail!("unexpected LDAP message tag 0x{:02x}", header[0]);
            }
            let len: usize = if header[1] < 0x80 {
                header[1] as usize
            } else {
                let n = (header[1] & 0x7F) as usize;
                if n == 0 || n > 4 {
                    bail!("unsupported LDAP message length header 0x{:02x}", header[1]);
                }
                let mut lb = [0u8; 4];
                self.stream.read_exact(&mut lb[4 - n..]).await?;
                u32::from_be_bytes(lb) as usize
            };
            if len > MAX_LDAP_MESSAGE {
                bail!("LDAP message exceeds {MAX_LDAP_MESSAGE} bytes ({len})");
            }
            let mut body = vec![0u8; len];
            self.stream.read_exact(&mut body).await?;
            let mut r = BerReader::new(&body);
            let msg_id = r.read_int()?;
            let (op_tag, op_val) = r.read_tlv()?;
            let controls = if !r.is_empty() {
                match r.read_tlv() {
                    Ok((TAG_CONTROLS, ctrl_val)) => Some(ctrl_val.to_vec()),
                    _ => None,
                }
            } else {
                None
            };
            Ok((msg_id, op_tag, op_val.to_vec(), controls))
        };
        tokio::time::timeout(wait, fut)
            .await
            .context("LDAP read timed out")?
    }

    async fn simple_bind(&mut self, dn: &str, password: &str) -> Result<()> {
        if dn.trim().is_empty() || password.is_empty() {
            bail!("empty LDAP bind credentials");
        }
        let id = self.alloc_id();
        let bind_req = encode_constructed(
            APP_BIND_REQUEST,
            &[
                encode_int(3), // LDAPv3
                encode_octet_string(dn.as_bytes()),
                encode_tlv(0x80, password.as_bytes()), // Simple authentication
            ],
        );
        self.send_msg(id, bind_req).await?;
        let deadline = Instant::now() + self.timeout;
        let (tag, val) = loop {
            let (rid, tag, val, _) = self.read_msg_until(deadline).await?;
            if rid == 0 {
                continue; // unsolicited notification
            }
            if rid != id {
                bail!("unexpected LDAP message id {rid} (expected {id})");
            }
            break (tag, val);
        };
        if tag != APP_BIND_RESPONSE {
            bail!("expected BindResponse (0x61), got 0x{tag:02x}");
        }
        let mut r = BerReader::new(&val);
        let code = r.read_int()?;
        let _matched = r.read_string().unwrap_or_default();
        let diag = r.read_string().unwrap_or_default();
        if code != 0 {
            bail!("LDAP bind rejected (code {code}): {diag}");
        }
        Ok(())
    }

    async fn search_page(
        &mut self,
        base_dn: &str,
        filter: &Filter,
        attrs: &[&str],
        size_limit: i64,
        paging: Option<(i64, &[u8])>,
        deadline: Instant,
    ) -> Result<(Vec<LdapEntry>, Option<Vec<u8>>)> {
        let id = self.alloc_id();
        let attr_list: Vec<Vec<u8>> = attrs
            .iter()
            .map(|a| encode_octet_string(a.as_bytes()))
            .collect();
        let req = encode_constructed(
            APP_SEARCH_REQUEST,
            &[
                encode_octet_string(base_dn.as_bytes()),
                encode_enum(2), // wholeSubtree
                encode_enum(0), // neverDerefAliases
                encode_int(size_limit),
                encode_int(self.timeout.as_secs() as i64),
                encode_bool(false), // typesOnly
                filter.encode(),
                encode_sequence(&attr_list),
            ],
        );
        let controls = paging.map(|(ps, cookie)| encode_paged_results_controls(ps, cookie));
        self.send_msg_with_controls(id, req, controls).await?;

        let mut entries = Vec::new();
        loop {
            let (rid, tag, val, resp_controls) = self.read_msg_until(deadline).await?;
            if rid == 0 {
                continue;
            }
            if rid != id {
                bail!("unexpected LDAP search message id {rid} (expected {id})");
            }
            match tag {
                APP_SEARCH_RESULT_ENTRY => {
                    entries.push(parse_search_entry(&val)?);
                }
                APP_SEARCH_RESULT_REF => {
                    // Active Directory frequently emits referrals for Configuration/ForestDnsZones; skip cleanly.
                }
                APP_SEARCH_RESULT_DONE => {
                    let mut r = BerReader::new(&val);
                    let code = r.read_int()?;
                    // 0 = success, 4 = sizeLimitExceeded (partial results still usable)
                    if code != 0 && code != 4 {
                        let _matched = r.read_string().unwrap_or_default();
                        let diag = r.read_string().unwrap_or_default();
                        bail!("LDAP search failed (code {code}): {diag}");
                    }
                    let next_cookie = resp_controls
                        .as_deref()
                        .and_then(parse_paged_results_cookie)
                        .filter(|c| !c.is_empty());
                    return Ok((entries, next_cookie));
                }
                other => {
                    bail!("unexpected LDAP search response tag 0x{other:02x}");
                }
            }
        }
    }

    async fn search(
        &mut self,
        base_dn: &str,
        filter: &Filter,
        attrs: &[&str],
        size_limit: i64,
    ) -> Result<Vec<LdapEntry>> {
        let deadline = Instant::now() + self.timeout.saturating_mul(2);
        let (entries, _) = self
            .search_page(base_dn, filter, attrs, size_limit, None, deadline)
            .await?;
        Ok(entries)
    }

    /// Execute an RFC 2696 Simple Paged Results search so Active Directory domains with >1,000
    /// objects synchronize completely instead of being truncated at `MaxPageSize = 1000`.
    async fn search_paged(
        &mut self,
        base_dn: &str,
        filter: &Filter,
        attrs: &[&str],
        page_size: i64,
        max_entries: usize,
    ) -> Result<Vec<LdapEntry>> {
        let overall_deadline = Instant::now() + self.timeout.saturating_mul(6).max(Duration::from_secs(30));
        let mut all = Vec::new();
        let mut cookie: Vec<u8> = Vec::new();
        for _ in 0..MAX_SYNC_PAGES {
            let (page, next_cookie) = self
                .search_page(
                    base_dn,
                    filter,
                    attrs,
                    0, // let paging control govern page size
                    Some((page_size, &cookie)),
                    overall_deadline,
                )
                .await?;
            all.extend(page);
            if all.len() >= max_entries {
                all.truncate(max_entries);
                break;
            }
            match next_cookie {
                Some(c) if !c.is_empty() => cookie = c,
                _ => break,
            }
        }
        Ok(all)
    }

    async fn unbind(&mut self) {
        let id = self.alloc_id();
        let _ = self.send_msg(id, encode_tlv(APP_UNBIND_REQUEST, &[])).await;
    }
}

#[derive(Debug, Clone)]
struct LdapEntry {
    dn: String,
    attrs: HashMap<String, Vec<String>>,
}

impl LdapEntry {
    fn first(&self, name: &str) -> String {
        self.attrs
            .get(&name.to_ascii_lowercase())
            .and_then(|v| v.first())
            .cloned()
            .unwrap_or_default()
    }

    fn all(&self, name: &str) -> Vec<String> {
        self.attrs
            .get(&name.to_ascii_lowercase())
            .cloned()
            .unwrap_or_default()
    }
}

fn parse_search_entry(val: &[u8]) -> Result<LdapEntry> {
    let mut r = BerReader::new(val);
    let dn = r.read_string()?;
    let (seq_tag, attr_seq) = r.read_tlv()?;
    if seq_tag != TAG_SEQUENCE {
        bail!("expected PartialAttributeList SEQUENCE, got 0x{seq_tag:02x}");
    }
    let mut attrs: HashMap<String, Vec<String>> = HashMap::new();
    let mut ar = BerReader::new(attr_seq);
    while !ar.is_empty() {
        let (ptag, pval) = ar.read_tlv()?;
        if ptag != TAG_SEQUENCE {
            continue;
        }
        let mut pr = BerReader::new(pval);
        let name = pr.read_string()?.to_ascii_lowercase();
        let (stag, sval) = pr.read_tlv()?;
        if stag != TAG_SET {
            continue;
        }
        let mut sr = BerReader::new(sval);
        let mut values = Vec::new();
        while !sr.is_empty() {
            if let Ok(s) = sr.read_string() {
                values.push(s);
            } else {
                break;
            }
        }
        attrs.insert(name, values);
    }
    Ok(LdapEntry { dn, attrs })
}

async fn authenticate_user(
    cfg: &LdapConfig,
    username: &str,
    password: &str,
) -> Result<AuthenticatedUser> {
    let raw = username.trim();
    if raw.is_empty() || password.is_empty() {
        bail!("username and password are required");
    }
    let qualified = cfg.qualify_username(raw);
    let mut conn = LdapConn::connect(cfg).await?;
    conn.simple_bind(&qualified, password).await?;

    let short = LdapConfig::short_username(raw);
    let mut result = AuthenticatedUser {
        username: qualified.clone(),
        display_name: short.clone(),
        department: String::new(),
        dn: String::new(),
    };

    // Fail closed if allowed_group is configured without base_dn.
    if let Some(group) = &cfg.allowed_group
        && cfg.base_dn.is_empty()
    {
        conn.unbind().await;
        bail!("LDAP_BASE_DN is required when LDAP_ALLOWED_GROUP ({group:?}) is set");
    }

    // Query user details & group memberships if base_dn is configured.
    if !cfg.base_dn.is_empty() {
        let filter = Filter::And(vec![
            Filter::Eq("objectClass".into(), "user".into()),
            Filter::Or(vec![
                Filter::Eq("sAMAccountName".into(), short.clone()),
                Filter::Eq("userPrincipalName".into(), qualified.clone()),
            ]),
        ]);
        let entries = conn
            .search(
                &cfg.base_dn,
                &filter,
                &["displayName", "sAMAccountName", "department", "memberOf"],
                5,
            )
            .await
            .unwrap_or_default();
        if let Some(entry) = entries.first() {
            result.dn = entry.dn.clone();
            let dn_name = entry.first("displayName");
            if !dn_name.is_empty() {
                result.display_name = dn_name;
            }
            result.department = entry.first("department");
            if let Some(group) = &cfg.allowed_group {
                let groups = entry.all("memberOf");
                let mut authorized = matches_allowed_group(&groups, group);
                // Check nested AD group membership via LDAP_MATCHING_RULE_IN_CHAIN when direct memberOf didn't match.
                if !authorized && !result.dn.is_empty() {
                    let group_dn = if group.contains('=') {
                        Some(group.trim().to_string())
                    } else {
                        let grp_filter = Filter::And(vec![
                            Filter::Eq("objectClass".into(), "group".into()),
                            Filter::Or(vec![
                                Filter::Eq("cn".into(), group.trim().to_string()),
                                Filter::Eq("sAMAccountName".into(), group.trim().to_string()),
                            ]),
                        ]);
                        conn.search(&cfg.base_dn, &grp_filter, &["distinguishedName"], 2)
                            .await
                            .ok()
                            .and_then(|v| v.into_iter().next())
                            .map(|g| g.dn)
                    };
                    if let Some(gdn) = group_dn
                        && !gdn.is_empty()
                    {
                        let nested_filter = Filter::And(vec![
                            Filter::Eq("objectClass".into(), "user".into()),
                            Filter::Eq("distinguishedName".into(), result.dn.clone()),
                            Filter::ExtensibleMatch {
                                rule: OID_MATCHING_RULE_IN_CHAIN.into(),
                                attr: "memberOf".into(),
                                val: gdn,
                            },
                        ]);
                        if let Ok(found) = conn
                            .search(&cfg.base_dn, &nested_filter, &["distinguishedName"], 1)
                            .await
                            && !found.is_empty()
                        {
                            authorized = true;
                        }
                    }
                }
                if !authorized {
                    conn.unbind().await;
                    bail!("user {short:?} is not a member of required AD group {group:?}");
                }
            }
        } else if let Some(group) = &cfg.allowed_group {
            conn.unbind().await;
            bail!("could not verify AD group {group:?} for user {short:?}");
        }
    }
    conn.unbind().await;
    Ok(result)
}

async fn fetch_ad_snapshot(cfg: &LdapConfig) -> Result<AdSnapshot> {
    let mut conn = LdapConn::connect(cfg).await?;
    let bind_id = cfg.qualify_username(&cfg.bind_dn);
    conn.simple_bind(&bind_id, &cfg.bind_password).await?;

    let mut snap = AdSnapshot::default();

    // 1. Sync AD Computers (paged RFC 2696 so domains >1,000 objects are never truncated)
    let comp_filter = Filter::And(vec![
        Filter::Eq("objectCategory".into(), "computer".into()),
        Filter::Eq("objectClass".into(), "computer".into()),
    ]);
    let computers = conn
        .search_paged(
            &cfg.base_dn,
            &comp_filter,
            &["cn", "sAMAccountName", "dNSHostName", "description", "operatingSystem"],
            DEFAULT_PAGE_SIZE,
            10_000,
        )
        .await?;
    for entry in computers {
        let cn = entry.first("cn");
        let sam = entry.first("sAMAccountName").trim_end_matches('$').to_string();
        let name = if !cn.is_empty() { cn } else { sam.clone() };
        if name.is_empty() {
            continue;
        }
        let dns_name = entry.first("dNSHostName");
        let comp = Arc::new(AdComputer {
            name: name.clone(),
            dns_name: dns_name.clone(),
            description: entry.first("description"),
            os: entry.first("operatingSystem"),
            ou: extract_ou(&entry.dn),
            dn: entry.dn,
        });
        snap.computers_by_name
            .insert(name.to_ascii_lowercase(), Arc::clone(&comp));
        if !sam.is_empty() {
            snap.computers_by_name
                .insert(sam.to_ascii_lowercase(), Arc::clone(&comp));
        }
        if !dns_name.is_empty() {
            snap.computers_by_name
                .insert(dns_name.to_ascii_lowercase(), comp);
        }
        snap.computer_count += 1;
    }

    // 2. Sync AD Users (paged RFC 2696)
    let user_filter = Filter::And(vec![
        Filter::Eq("objectCategory".into(), "person".into()),
        Filter::Eq("objectClass".into(), "user".into()),
    ]);
    let users = conn
        .search_paged(
            &cfg.base_dn,
            &user_filter,
            &["sAMAccountName", "displayName", "userPrincipalName", "department", "title"],
            DEFAULT_PAGE_SIZE,
            20_000,
        )
        .await?;
    for entry in users {
        let sam = entry.first("sAMAccountName");
        if sam.is_empty() {
            continue;
        }
        let upn = entry.first("userPrincipalName");
        let user = Arc::new(AdUser {
            sam: sam.clone(),
            display_name: entry.first("displayName"),
            upn: upn.clone(),
            department: entry.first("department"),
            title: entry.first("title"),
        });
        snap.users_by_sam
            .insert(sam.to_ascii_lowercase(), Arc::clone(&user));
        if !upn.is_empty() {
            snap.users_by_sam.insert(upn.to_ascii_lowercase(), user);
        }
        snap.user_count += 1;
    }

    conn.unbind().await;
    Ok(snap)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::net::TcpListener;

    fn make_entry(dn: &str, attrs: &[(&str, &[&str])]) -> Vec<u8> {
        let attr_vecs: Vec<Vec<u8>> = attrs
            .iter()
            .map(|(k, vals)| {
                let set_items: Vec<Vec<u8>> = vals
                    .iter()
                    .map(|v| encode_octet_string(v.as_bytes()))
                    .collect();
                encode_sequence(&[
                    encode_octet_string(k.as_bytes()),
                    encode_constructed(TAG_SET, &set_items),
                ])
            })
            .collect();
        encode_constructed(
            APP_SEARCH_RESULT_ENTRY,
            &[
                encode_octet_string(dn.as_bytes()),
                encode_sequence(&attr_vecs),
            ],
        )
    }

    fn make_result(tag: u8, code: i64, diag: &str) -> Vec<u8> {
        encode_constructed(
            tag,
            &[
                encode_enum(code),
                encode_octet_string(b""),
                encode_octet_string(diag.as_bytes()),
            ],
        )
    }

    async fn spawn_mock_ad() -> (String, tokio::task::JoinHandle<()>) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let handle = tokio::spawn(async move {
            while let Ok((mut sock, _)) = listener.accept().await {
                tokio::spawn(async move {
                    let mut search_count = 0usize;
                    loop {
                        let mut hdr = [0u8; 2];
                        if sock.read_exact(&mut hdr).await.is_err() {
                            break;
                        }
                        let len: usize = if hdr[1] < 0x80 {
                            hdr[1] as usize
                        } else {
                            let n = (hdr[1] & 0x7F) as usize;
                            let mut lb = [0u8; 4];
                            if sock.read_exact(&mut lb[4 - n..]).await.is_err() {
                                break;
                            }
                            u32::from_be_bytes(lb) as usize
                        };
                        let mut body = vec![0u8; len];
                        if sock.read_exact(&mut body).await.is_err() {
                            break;
                        }
                        let mut r = BerReader::new(&body);
                        let msg_id = r.read_int().unwrap();
                        let (op_tag, op_val) = r.read_tlv().unwrap();
                        match op_tag {
                            APP_BIND_REQUEST => {
                                let mut br = BerReader::new(op_val);
                                let _ver = br.read_int().unwrap();
                                let dn = br.read_string().unwrap();
                                let (_ptag, pw) = br.read_tlv().unwrap();
                                let ok = (dn == "EMCNET\\Administrator" && pw == b"Admin@2026")
                                    || (dn == "EMCNET\\felipe" && pw == b"Secret123")
                                    || (dn == "EMCNET\\estagiario" && pw == b"Secret123");
                                let resp = if ok {
                                    make_result(APP_BIND_RESPONSE, 0, "")
                                } else {
                                    make_result(APP_BIND_RESPONSE, 49, "invalid credentials")
                                };
                                let pkt = encode_sequence(&[encode_int(msg_id), resp]);
                                let _ = sock.write_all(&pkt).await;
                            }
                            APP_SEARCH_REQUEST => {
                                search_count += 1;
                                let raw_str = String::from_utf8_lossy(op_val);
                                let entries = if raw_str.contains("1.2.840.113556.1.4.1941") {
                                    // Nested group check: only nested_admin is in TI-Admins via subgroup
                                    if raw_str.contains("nested_admin") && raw_str.contains("TI-Admins") {
                                        vec![make_entry(
                                            "CN=Nested Admin,OU=TI,DC=emcnet,DC=local",
                                            &[("distinguishedName", &["CN=Nested Admin,OU=TI,DC=emcnet,DC=local"])],
                                        )]
                                    } else {
                                        Vec::new()
                                    }
                                } else if raw_str.contains("group") && raw_str.contains("TI-Admins") {
                                    vec![make_entry(
                                        "CN=TI-Admins,OU=Grupos,DC=emcnet,DC=local",
                                        &[("distinguishedName", &["CN=TI-Admins,OU=Grupos,DC=emcnet,DC=local"])],
                                    )]
                                } else if raw_str.contains("computer") {
                                    vec![make_entry(
                                        "CN=SRV-TS01,OU=Servidores,DC=emcnet,DC=local",
                                        &[
                                            ("cn", &["SRV-TS01"]),
                                            ("sAMAccountName", &["SRV-TS01$"]),
                                            ("dNSHostName", &["srv-ts01.emcnet.local"]),
                                            ("description", &["Servidor de Estacoes RDS"]),
                                            ("operatingSystem", &["Windows Server 2022"]),
                                        ],
                                    )]
                                } else if raw_str.contains("felipe") {
                                    vec![make_entry(
                                        "CN=Felipe Monteiro,OU=TI,DC=emcnet,DC=local",
                                        &[
                                            ("displayName", &["Felipe Monteiro"]),
                                            ("sAMAccountName", &["felipe"]),
                                            ("department", &["TI"]),
                                            ("memberOf", &["CN=TI-Admins,OU=Grupos,DC=emcnet,DC=local"]),
                                        ],
                                    )]
                                } else if raw_str.contains("estagiario") {
                                    vec![make_entry(
                                        "CN=Estagiario,OU=Financeiro,DC=emcnet,DC=local",
                                        &[
                                            ("displayName", &["Joao Estagiario"]),
                                            ("sAMAccountName", &["estagiario"]),
                                            ("department", &["Financeiro"]),
                                            ("memberOf", &["CN=Usuarios,OU=Grupos,DC=emcnet,DC=local"]),
                                        ],
                                    )]
                                } else if raw_str.contains("person") || search_count >= 2 {
                                    vec![make_entry(
                                        "CN=Maria Silva,OU=Financeiro,DC=emcnet,DC=local",
                                        &[
                                            ("sAMAccountName", &["maria"]),
                                            ("displayName", &["Maria Silva"]),
                                            ("userPrincipalName", &["maria@emcnet.local"]),
                                            ("department", &["Financeiro"]),
                                        ],
                                    )]
                                } else {
                                    Vec::new()
                                };
                                for e in entries {
                                    let pkt = encode_sequence(&[encode_int(msg_id), e]);
                                    let _ = sock.write_all(&pkt).await;
                                }
                                let done = encode_sequence(&[
                                    encode_int(msg_id),
                                    make_result(APP_SEARCH_RESULT_DONE, 0, ""),
                                ]);
                                let _ = sock.write_all(&done).await;
                            }
                            APP_UNBIND_REQUEST => break,
                            _ => break,
                        }
                    }
                });
            }
        });
        (format!("ldap://{addr}"), handle)
    }

    #[tokio::test]
    async fn ldap_auth_group_check_and_directory_enrichment() {
        let (url, _srv) = spawn_mock_ad().await;
        let cfg = LdapConfig {
            url,
            base_dn: "DC=emcnet,DC=local".into(),
            bind_dn: "Administrator".into(),
            bind_password: "Admin@2026".into(),
            domain: Some("EMCNET".into()),
            allowed_group: Some("TI-Admins".into()),
            ca_cert: None,
            insecure_tls: false,
            timeout: Duration::from_secs(5),
        };
        assert!(!format!("{cfg:?}").contains("Admin@2026"));
        let svc = LdapService::new(cfg);

        // 1. Authorized AD member passes
        let user = svc.authenticate("felipe", "Secret123").await.unwrap();
        assert_eq!(user.display_name, "Felipe Monteiro");
        assert_eq!(user.department, "TI");

        // 2. Wrong password rejected
        assert!(svc.authenticate("felipe", "WrongPass").await.is_err());

        // 3. Valid AD password but NOT in TI-Admins group -> rejected
        assert!(svc.authenticate("estagiario", "Secret123").await.is_err());

        // 4. Directory sync loads computers & users and enriches host metadata
        let (comps, users) = svc.sync_now().await.unwrap();
        assert_eq!(comps, 1);
        assert_eq!(users, 1);
        let snap = svc.snapshot();
        let enriched = snap.enrich("SRV-TS01", "EMCNET\\maria");
        assert_eq!(enriched.display_name, "Maria Silva");
        assert_eq!(enriched.department, "Financeiro");
        assert_eq!(enriched.ou, "Servidores");
        assert_eq!(enriched.dns_name, "srv-ts01.emcnet.local");
        assert_eq!(enriched.description, "Servidor de Estacoes RDS");
        assert_eq!(enriched.os, "Windows Server 2022");

        // 5. UPN lookup works even when full UPN is passed
        let upn_enriched = snap.enrich("SRV-TS01", "maria@emcnet.local");
        assert_eq!(upn_enriched.display_name, "Maria Silva");
    }

    #[tokio::test]
    async fn allowed_group_fails_closed_when_base_dn_empty() {
        let (url, _srv) = spawn_mock_ad().await;
        let cfg = LdapConfig {
            url,
            base_dn: String::new(),
            bind_dn: String::new(),
            bind_password: String::new(),
            domain: Some("EMCNET".into()),
            allowed_group: Some("TI-Admins".into()),
            ca_cert: None,
            insecure_tls: false,
            timeout: Duration::from_secs(5),
        };
        let svc = LdapService::new(cfg);
        assert!(svc.authenticate("felipe", "Secret123").await.is_err());
    }

    #[test]
    fn extract_ou_handles_escaped_commas_and_url_validation() {
        assert_eq!(
            extract_ou(r"CN=PC-01,OU=TI\, Infraestrutura,DC=empresa,DC=local"),
            "TI, Infraestrutura"
        );
        assert!(parse_ldap_url("http://dc01:389").is_err());
        assert_eq!(
            parse_ldap_url("ldaps://dc01.empresa.local:636/DC=empresa").unwrap(),
            (true, "dc01.empresa.local".to_string(), 636)
        );
    }
}
