//! Pure-Rust LDAPv3 / Active Directory client for iRemote.
//!
//! Supports:
//! * Simple Bind authentication against Windows Server Active Directory (`ldap://` and `ldaps://`)
//! * Optional AD group membership authorization (`AIRHAND_LDAP_ALLOWED_GROUP`)
//! * Cached Active Directory computer & user directory sync (`displayName`, `department`, `dNSHostName`,
//!   `description`, OU) so remote stations can be searched by real person name, department, FQDN or description.

pub mod ber;

use std::collections::HashMap;
use std::pin::Pin;
use std::sync::{Arc, RwLock};
use std::task::{Context as TaskContext, Poll};
use std::time::Duration;

use anyhow::{Context, Result, anyhow, bail};
use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::pki_types::{CertificateDer, ServerName, UnixTime};
use rustls::{ClientConfig, DigitallySignedStruct, SignatureScheme};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, ReadBuf};
use tokio::net::TcpStream;
use tokio_rustls::TlsConnector;
use tracing::{info, warn};

use crate::ber::{
    APP_BIND_REQUEST, APP_BIND_RESPONSE, APP_SEARCH_REQUEST, APP_SEARCH_RESULT_DONE,
    APP_SEARCH_RESULT_ENTRY, APP_SEARCH_RESULT_REF, APP_UNBIND_REQUEST, BerReader, Filter,
    TAG_SEQUENCE, TAG_SET, encode_bool, encode_constructed, encode_enum, encode_int,
    encode_octet_string, encode_sequence, encode_tlv,
};

const MAX_LDAP_MESSAGE: usize = 8 * 1024 * 1024;
const DEFAULT_SYNC_INTERVAL: Duration = Duration::from_secs(300);

/// Active Directory / LDAP connection settings read from environment variables.
#[derive(Debug, Clone)]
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
    /// Skip TLS certificate verification for internal self-signed LDAPS servers
    pub insecure_tls: bool,
    /// Network timeout per LDAP operation
    pub timeout: Duration,
}

impl LdapConfig {
    /// Load LDAP configuration from `AIRHAND_LDAP_*` environment variables.
    /// Returns `None` when `AIRHAND_LDAP_URL` is unset or empty.
    pub fn from_env() -> Option<Self> {
        let env_non_empty = |k: &str| {
            std::env::var(k)
                .ok()
                .map(|v| v.trim().to_string())
                .filter(|v| !v.is_empty())
        };
        let url = env_non_empty("AIRHAND_LDAP_URL")?;
        let base_dn = env_non_empty("AIRHAND_LDAP_BASE_DN").unwrap_or_default();
        let bind_dn = env_non_empty("AIRHAND_LDAP_BIND_DN").unwrap_or_default();
        let bind_password = std::env::var("AIRHAND_LDAP_BIND_PASSWORD").unwrap_or_default();
        let domain = env_non_empty("AIRHAND_LDAP_DOMAIN");
        let allowed_group = env_non_empty("AIRHAND_LDAP_ALLOWED_GROUP");
        let insecure_tls = env_non_empty("AIRHAND_LDAP_INSECURE_TLS")
            .map(|v| matches!(v.to_ascii_lowercase().as_str(), "1" | "true" | "yes" | "on"))
            .unwrap_or(false);
        let timeout_secs = env_non_empty("AIRHAND_LDAP_TIMEOUT_SECS")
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
    pub dns_name: String,
    pub description: String,
}

/// In-memory snapshot of Active Directory computers & users for <1 ms search enrichment.
#[derive(Debug, Clone, Default)]
pub struct AdSnapshot {
    pub computers_by_name: HashMap<String, AdComputer>,
    pub users_by_sam: HashMap<String, AdUser>,
    pub computer_count: usize,
    pub user_count: usize,
}

impl AdSnapshot {
    /// Resolve AD display name, department/OU, FQDN, and computer description for a registered host.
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
            if !comp.ou.is_empty() {
                out.department = comp.ou.clone();
            }
        }
        let sam = LdapConfig::short_username(username).to_ascii_lowercase();
        if !sam.is_empty()
            && let Some(user) = self.users_by_sam.get(&sam)
        {
            if !user.display_name.is_empty() {
                out.display_name = user.display_name.clone();
            }
            if !user.department.is_empty() {
                out.department = user.department.clone();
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
    snapshot: Arc<RwLock<AdSnapshot>>,
}

impl LdapService {
    pub fn new(config: LdapConfig) -> Self {
        Self {
            config: Arc::new(config),
            snapshot: Arc::new(RwLock::new(AdSnapshot::default())),
        }
    }

    pub fn config(&self) -> &LdapConfig {
        &self.config
    }

    pub fn snapshot(&self) -> AdSnapshot {
        self.snapshot
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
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
        let snap = fetch_ad_snapshot(&self.config).await?;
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

/// Extract the nearest `OU=...` segment from an LDAP distinguishedName.
pub fn extract_ou(dn: &str) -> String {
    for part in dn.split(',') {
        let p = part.trim();
        if let Some(val) = p
            .strip_prefix("OU=")
            .or_else(|| p.strip_prefix("ou="))
        {
            return val.trim().to_string();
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

#[derive(Debug)]
struct InsecureVerifier;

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
        _message: &[u8],
        _cert: &CertificateDer<'_>,
        _dss: &DigitallySignedStruct,
    ) -> std::result::Result<HandshakeSignatureValid, rustls::Error> {
        Ok(HandshakeSignatureValid::assertion())
    }

    fn verify_tls13_signature(
        &self,
        _message: &[u8],
        _cert: &CertificateDer<'_>,
        _dss: &DigitallySignedStruct,
    ) -> std::result::Result<HandshakeSignatureValid, rustls::Error> {
        Ok(HandshakeSignatureValid::assertion())
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        vec![
            SignatureScheme::RSA_PKCS1_SHA256,
            SignatureScheme::RSA_PKCS1_SHA384,
            SignatureScheme::RSA_PKCS1_SHA512,
            SignatureScheme::RSA_PSS_SHA256,
            SignatureScheme::RSA_PSS_SHA384,
            SignatureScheme::RSA_PSS_SHA512,
            SignatureScheme::ECDSA_NISTP256_SHA256,
            SignatureScheme::ECDSA_NISTP384_SHA384,
            SignatureScheme::ED25519,
        ]
    }
}

fn parse_ldap_url(url: &str) -> Result<(bool, String, u16)> {
    let trimmed = url.trim().trim_end_matches('/');
    let (tls, rest) = if let Some(r) = trimmed.strip_prefix("ldaps://") {
        (true, r)
    } else if let Some(r) = trimmed.strip_prefix("ldap://") {
        (false, r)
    } else {
        (false, trimmed)
    };
    let default_port = if tls { 636 } else { 389 };
    if rest.starts_with('[') {
        if let Some((h, p)) = rest.rsplit_once("]:") {
            let host = h.trim_start_matches('[').to_string();
            let port: u16 = p.parse().context("invalid LDAP port")?;
            return Ok((tls, host, port));
        }
        return Ok((tls, rest.trim_matches(&['[', ']'][..]).to_string(), default_port));
    }
    if let Some((h, p)) = rest.rsplit_once(':')
        && let Ok(port) = p.parse::<u16>()
    {
        return Ok((tls, h.to_string(), port));
    }
    Ok((tls, rest.to_string(), default_port))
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
                    .with_custom_certificate_verifier(Arc::new(InsecureVerifier))
                    .with_no_client_auth()
            } else {
                // Use empty roots unless insecure_tls is enabled for self-signed AD certs;
                // warn clearly so admins know to enable AIRHAND_LDAP_INSECURE_TLS=true for internal CAs.
                ClientConfig::builder_with_provider(Arc::new(rustls::crypto::ring::default_provider()))
                    .with_safe_default_protocol_versions()?
                    .with_root_certificates(rustls::RootCertStore::empty())
                    .with_no_client_auth()
            };
            tls_cfg.alpn_protocols = Vec::new();
            let connector = TlsConnector::from(Arc::new(tls_cfg));
            let sni = ServerName::try_from(host.clone())
                .map_err(|_| anyhow!("invalid LDAPS hostname {host:?}"))?;
            let tls_stream = tokio::time::timeout(cfg.timeout, connector.connect(sni, tcp))
                .await
                .context("LDAPS handshake timed out")?
                .context("LDAPS TLS handshake failed (for internal self-signed AD certs set AIRHAND_LDAP_INSECURE_TLS=true)")?;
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
        let pkt = encode_sequence(&[encode_int(msg_id), op]);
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

    async fn read_msg(&mut self) -> Result<(i64, u8, Vec<u8>)> {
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
            Ok((msg_id, op_tag, op_val.to_vec()))
        };
        tokio::time::timeout(self.timeout, fut)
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
        let (_rid, tag, val) = self.read_msg().await?;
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

    async fn search(
        &mut self,
        base_dn: &str,
        filter: &Filter,
        attrs: &[&str],
        size_limit: i64,
    ) -> Result<Vec<LdapEntry>> {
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
        self.send_msg(id, req).await?;

        let mut entries = Vec::new();
        loop {
            let (_rid, tag, val) = self.read_msg().await?;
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
                    break;
                }
                other => {
                    bail!("unexpected LDAP search response tag 0x{other:02x}");
                }
            }
        }
        Ok(entries)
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
                if !matches_allowed_group(&groups, group) {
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

    // 1. Sync AD Computers
    let comp_filter = Filter::And(vec![
        Filter::Eq("objectCategory".into(), "computer".into()),
        Filter::Eq("objectClass".into(), "computer".into()),
    ]);
    let computers = conn
        .search(
            &cfg.base_dn,
            &comp_filter,
            &["cn", "sAMAccountName", "dNSHostName", "description", "operatingSystem"],
            2000,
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
        let comp = AdComputer {
            name: name.clone(),
            dns_name: dns_name.clone(),
            description: entry.first("description"),
            os: entry.first("operatingSystem"),
            ou: extract_ou(&entry.dn),
            dn: entry.dn,
        };
        snap.computers_by_name
            .insert(name.to_ascii_lowercase(), comp.clone());
        if !sam.is_empty() {
            snap.computers_by_name
                .insert(sam.to_ascii_lowercase(), comp.clone());
        }
        if !dns_name.is_empty() {
            snap.computers_by_name
                .insert(dns_name.to_ascii_lowercase(), comp);
        }
        snap.computer_count += 1;
    }

    // 2. Sync AD Users
    let user_filter = Filter::And(vec![
        Filter::Eq("objectCategory".into(), "person".into()),
        Filter::Eq("objectClass".into(), "user".into()),
    ]);
    let users = conn
        .search(
            &cfg.base_dn,
            &user_filter,
            &["sAMAccountName", "displayName", "userPrincipalName", "department", "title"],
            4000,
        )
        .await?;
    for entry in users {
        let sam = entry.first("sAMAccountName");
        if sam.is_empty() {
            continue;
        }
        let upn = entry.first("userPrincipalName");
        let user = AdUser {
            sam: sam.clone(),
            display_name: entry.first("displayName"),
            upn: upn.clone(),
            department: entry.first("department"),
            title: entry.first("title"),
        };
        snap.users_by_sam
            .insert(sam.to_ascii_lowercase(), user.clone());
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
                                let entries = if raw_str.contains("computer") {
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
                                } else if search_count >= 2 || raw_str.contains("person") {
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
            insecure_tls: false,
            timeout: Duration::from_secs(5),
        };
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
        assert_eq!(enriched.dns_name, "srv-ts01.emcnet.local");
        assert_eq!(enriched.description, "Servidor de Estacoes RDS");
    }
}
