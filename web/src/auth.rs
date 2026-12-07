//! Autenticação do Console Web iRemote: senha local (`IREMOTE_WEB_PASSWORD` / `AIRHAND_WEB_PASSWORD`)
//! e/ou Active Directory (`IREMOTE_LDAP_*` / `AIRHAND_LDAP_*`).
//!
//! Usa sessões aleatórias de 256 bits por usuário (armazenadas em memória com TTL e revogação via `/logout`),
//! limite de tentativas por IP (anti brute-force / anti lockout do AD) e comparação em tempo constante.

use std::collections::{HashMap, VecDeque};
use std::net::IpAddr;
use std::sync::{Arc, Mutex, RwLock};
use std::time::{Duration, Instant};

use airhand_link::secure::Identity;
use axum::extract::{ConnectInfo, Request, State};
use axum::http::header::{AUTHORIZATION, COOKIE, SET_COOKIE, WWW_AUTHENTICATE};
use axum::http::{HeaderMap, HeaderValue, StatusCode};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use base64::Engine;
use sha2::{Digest, Sha256};

use crate::http::{App, Conn};

const COOKIE_NAME: &str = "iremote_auth";
const LEGACY_COOKIE_NAME: &str = "airhand_auth";
const MAX_SESSIONS: usize = 4096;
const FAIL_WINDOW: Duration = Duration::from_secs(5 * 60);
const FAIL_LIMIT: usize = 10;
const MAX_INFLIGHT_PER_IP: usize = 2;

/// Sessão autenticada anexada às extensions da requisição.
#[derive(Debug, Clone)]
pub struct AuthSession {
    pub username: String,
    pub display_name: String,
    pub via_ldap: bool,
}

struct StoredSession {
    info: AuthSession,
    expires_at: Instant,
}

pub struct Auth {
    password: Option<String>,
    ldap: Option<Arc<airhand_ldap::LdapService>>,
    ttl: Duration,
    sessions: RwLock<HashMap<String, StoredSession>>,
    failures: Mutex<HashMap<IpAddr, VecDeque<Instant>>>,
    inflight: Mutex<HashMap<IpAddr, usize>>,
}

impl Auth {
    pub fn new(password: String) -> Self {
        Self::with_ldap(Some(password), None, Duration::from_secs(12 * 3600))
    }

    pub fn with_ldap(
        password: Option<String>,
        ldap: Option<Arc<airhand_ldap::LdapService>>,
        ttl: Duration,
    ) -> Self {
        Self {
            password,
            ldap,
            ttl: ttl.max(Duration::from_secs(60)),
            sessions: RwLock::new(HashMap::new()),
            failures: Mutex::new(HashMap::new()),
            inflight: Mutex::new(HashMap::new()),
        }
    }

    fn extract_cookie(headers: &HeaderMap) -> Option<String> {
        headers
            .get_all(COOKIE)
            .iter()
            .filter_map(|v| v.to_str().ok())
            .flat_map(|v| v.split(';'))
            .filter_map(|kv| {
                let kv = kv.trim();
                kv.strip_prefix(COOKIE_NAME)
                    .or_else(|| kv.strip_prefix(LEGACY_COOKIE_NAME))?
                    .strip_prefix('=')
            })
            .map(|v| v.trim().to_string())
            .find(|v| !v.is_empty())
    }

    /// Valida o cookie da requisição contra a tabela de sessões ativas.
    fn session_from_cookie(&self, headers: &HeaderMap) -> Option<AuthSession> {
        let token = Self::extract_cookie(headers)?;
        let now = Instant::now();
        let sessions = self.sessions.read().unwrap_or_else(|e| e.into_inner());
        let stored = sessions.get(&token)?;
        if stored.expires_at > now {
            Some(stored.info.clone())
        } else {
            None
        }
    }

    fn issue_session(&self, info: AuthSession) -> String {
        // 256-bit OS-CSPRNG token
        let token = hex(Identity::generate().private());
        let now = Instant::now();
        let mut sessions = self.sessions.write().unwrap_or_else(|e| e.into_inner());
        if sessions.len() >= MAX_SESSIONS {
            sessions.retain(|_, s| s.expires_at > now);
        }
        if sessions.len() >= MAX_SESSIONS {
            // Evict the soonest-expiring session if still full
            if let Some(oldest) = sessions
                .iter()
                .min_by_key(|(_, s)| s.expires_at)
                .map(|(k, _)| k.clone())
            {
                sessions.remove(&oldest);
            }
        }
        sessions.insert(
            token.clone(),
            StoredSession {
                info,
                expires_at: now + self.ttl,
            },
        );
        token
    }

    pub fn revoke_cookie(&self, headers: &HeaderMap) {
        if let Some(token) = Self::extract_cookie(headers) {
            self.sessions
                .write()
                .unwrap_or_else(|e| e.into_inner())
                .remove(&token);
        }
    }

    fn is_rate_limited(&self, ip: IpAddr) -> bool {
        let now = Instant::now();
        let mut map = self.failures.lock().unwrap_or_else(|e| e.into_inner());
        let Some(q) = map.get_mut(&ip) else {
            return false;
        };
        while q.front().is_some_and(|&t| now.saturating_duration_since(t) >= FAIL_WINDOW) {
            q.pop_front();
        }
        q.len() >= FAIL_LIMIT
    }

    fn record_failure(&self, ip: IpAddr) {
        let now = Instant::now();
        let mut map = self.failures.lock().unwrap_or_else(|e| e.into_inner());
        if map.len() > 4096 {
            map.retain(|_, q| {
                while q.front().is_some_and(|&t| now.saturating_duration_since(t) >= FAIL_WINDOW) {
                    q.pop_front();
                }
                !q.is_empty()
            });
        }
        map.entry(ip).or_default().push_back(now);
    }

    fn enter_inflight(&self, ip: IpAddr) -> Option<InflightAuth<'_>> {
        let mut map = self.inflight.lock().unwrap_or_else(|e| e.into_inner());
        let n = map.entry(ip).or_default();
        if *n >= MAX_INFLIGHT_PER_IP {
            return None;
        }
        *n += 1;
        Some(InflightAuth {
            map: &self.inflight,
            ip,
        })
    }

    /// Extrai `(usuario, senha)` do cabeçalho HTTP Basic Auth.
    fn parse_basic(headers: &HeaderMap) -> Option<(String, String)> {
        let value = headers.get(AUTHORIZATION)?.to_str().ok()?;
        let (scheme, encoded) = value.trim().split_once(' ')?;
        if !scheme.eq_ignore_ascii_case("basic") {
            return None;
        }
        let decoded = base64::engine::general_purpose::STANDARD
            .decode(encoded.trim())
            .ok()?;
        let decoded = String::from_utf8_lossy(&decoded);
        let (user, pass) = decoded.split_once(':')?;
        Some((user.to_string(), pass.to_string()))
    }

    /// `None`：没有提供密码；`Some(ok)`：提供了，是否正确（只检查本地密码，测试用）
    #[cfg(test)]
    fn basic(&self, headers: &HeaderMap) -> Option<bool> {
        let value = headers.get(AUTHORIZATION)?.to_str().ok()?;
        let (scheme, _) = value.trim().split_once(' ')?;
        if !scheme.eq_ignore_ascii_case("basic") {
            return None;
        }
        let Some((_user, password)) = Self::parse_basic(headers) else {
            return Some(false);
        };
        Some(
            self.password
                .as_deref()
                .is_some_and(|p| same(&password, p)),
        )
    }

    /// Autentica via senha local (`IREMOTE_WEB_PASSWORD` / `AIRHAND_WEB_PASSWORD`) ou Active Directory (`IREMOTE_LDAP_*` / `AIRHAND_LDAP_*`).
    async fn authenticate_basic(&self, headers: &HeaderMap) -> Option<Result<AuthSession, ()>> {
        let (user, password) = match Self::parse_basic(headers) {
            Some(pair) => pair,
            None => {
                // Header presente mas malformado (ex.: sem ':') conta como falha
                return headers
                    .get(AUTHORIZATION)
                    .and_then(|v| v.to_str().ok())
                    .filter(|v| v.trim_start().to_ascii_lowercase().starts_with("basic "))
                    .map(|_| Err(()));
            }
        };
        if let Some(local) = &self.password
            && same(&password, local)
        {
            let name = user.trim();
            return Some(Ok(AuthSession {
                username: if name.is_empty() {
                    "admin".to_string()
                } else {
                    name.to_string()
                },
                display_name: if name.is_empty() {
                    "iRemote Web".to_string()
                } else {
                    name.to_string()
                },
                via_ldap: false,
            }));
        }
        if let Some(ldap) = &self.ldap
            && !user.trim().is_empty()
            && !password.is_empty()
        {
            match ldap.authenticate(&user, &password).await {
                Ok(ad_user) => {
                    tracing::info!(
                        user = %ad_user.username,
                        display_name = %ad_user.display_name,
                        "iRemote Web login authorized via Active Directory"
                    );
                    return Some(Ok(AuthSession {
                        username: ad_user.username,
                        display_name: ad_user.display_name,
                        via_ldap: true,
                    }));
                }
                Err(e) => {
                    tracing::warn!(user = user.trim(), "iRemote Web LDAP login failed: {e:#}");
                }
            }
        }
        Some(Err(()))
    }

    fn set_cookie(&self, token: &str, secure: bool) -> HeaderValue {
        let secure = if secure { "; Secure" } else { "" };
        let max_age = self.ttl.as_secs();
        HeaderValue::from_str(&format!(
            "{COOKIE_NAME}={token}; Path=/; HttpOnly; SameSite=Strict; Max-Age={max_age}{secure}",
        ))
        .expect("valid cookie")
    }
}

struct InflightAuth<'a> {
    map: &'a Mutex<HashMap<IpAddr, usize>>,
    ip: IpAddr,
}

impl Drop for InflightAuth<'_> {
    fn drop(&mut self) {
        let mut map = self.map.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(n) = map.get_mut(&self.ip) {
            *n = n.saturating_sub(1);
            if *n == 0 {
                map.remove(&self.ip);
            }
        }
    }
}

/// Encerra a sessão do console web (`/logout`), revogando o token e expirando o cookie.
pub async fn logout(State(app): State<Arc<App>>, headers: HeaderMap) -> Response {
    if let Some(auth) = &app.auth {
        auth.revoke_cookie(&headers);
    }
    let mut res = (
        StatusCode::OK,
        "iRemote Web: sessão encerrada. Feche ou atualize a aba para fazer login novamente.",
    )
        .into_response();
    let h = res.headers_mut();
    h.append(
        SET_COOKIE,
        HeaderValue::from_static("iremote_auth=; Path=/; HttpOnly; SameSite=Strict; Max-Age=0"),
    );
    h.append(
        SET_COOKIE,
        HeaderValue::from_static("airhand_auth=; Path=/; HttpOnly; SameSite=Strict; Max-Age=0"),
    );
    res
}

/// Middleware de autenticação: sem senha/LDAP passa direto; com auth exige HTTPS em rede remota
/// (a menos que `allow_http` esteja habilitado para proxy reverso), aplica rate-limit por IP
/// e emite cookie de sessão aleatório de 256 bits.
pub async fn check(State(app): State<Arc<App>>, mut req: Request, next: Next) -> Response {
    let Some(auth) = &app.auth else {
        return next.run(req).await;
    };
    let peer_ip = req
        .extensions()
        .get::<ConnectInfo<std::net::SocketAddr>>()
        .map(|c| c.0.ip())
        .unwrap_or(IpAddr::V4(std::net::Ipv4Addr::LOCALHOST));
    let secure = req.extensions().get::<Conn>().is_some_and(|c| c.tls);

    // Não desafiar Basic Auth em HTTP texto claro fora de localhost (protege credenciais AD na rede).
    if !secure && !peer_ip.is_loopback() && !app.allow_http {
        if let Some(host) = req
            .headers()
            .get(axum::http::header::HOST)
            .and_then(|v| v.to_str().ok())
            .filter(|h| !h.is_empty() && !h.contains(['\r', '\n', ' ']))
        {
            let pq = req
                .uri()
                .path_and_query()
                .map(|p| p.as_str())
                .unwrap_or("/");
            if let Ok(loc) = HeaderValue::from_str(&format!("https://{host}{pq}")) {
                return (
                    StatusCode::PERMANENT_REDIRECT,
                    [(axum::http::header::LOCATION, loc)],
                    "iRemote Web requires HTTPS",
                )
                    .into_response();
            }
        }
        return (
            StatusCode::UPGRADE_REQUIRED,
            "iRemote Web requires HTTPS for authentication",
        )
            .into_response();
    }

    if let Some(session) = auth.session_from_cookie(req.headers()) {
        req.extensions_mut().insert(session);
        return next.run(req).await;
    }

    if auth.is_rate_limited(peer_ip) {
        return (
            StatusCode::TOO_MANY_REQUESTS,
            "iRemote: muitas tentativas de login incorretas. Aguarde alguns minutos.",
        )
            .into_response();
    }

    let Some(_inflight) = auth.enter_inflight(peer_ip) else {
        return (
            StatusCode::TOO_MANY_REQUESTS,
            "iRemote: muitas tentativas de login simultâneas.",
        )
            .into_response();
    };

    match auth.authenticate_basic(req.headers()).await {
        Some(Ok(session)) => {
            let token = auth.issue_session(session.clone());
            req.extensions_mut().insert(session);
            let mut res = next.run(req).await;
            res.headers_mut()
                .append(SET_COOKIE, auth.set_cookie(&token, secure));
            res
        }
        Some(Err(())) => {
            auth.record_failure(peer_ip);
            tokio::time::sleep(Duration::from_millis(500)).await;
            unauthorized()
        }
        None => unauthorized(),
    }
}

fn unauthorized() -> Response {
    (
        StatusCode::UNAUTHORIZED,
        [(
            WWW_AUTHENTICATE,
            HeaderValue::from_static(r#"Basic realm="iRemote", charset="UTF-8""#),
        )],
        "iRemote: login required",
    )
        .into_response()
}

/// 比较时间与内容无关（先各自取哈希，再逐字节比较，并用 black_box 防止 LTO 退化为短路比较）
fn same(a: &str, b: &str) -> bool {
    let (a, b) = (Sha256::digest(a.as_bytes()), Sha256::digest(b.as_bytes()));
    let diff = a.iter().zip(b.iter()).fold(0u8, |acc, (x, y)| {
        acc | (std::hint::black_box(*x) ^ std::hint::black_box(*y))
    });
    std::hint::black_box(diff) == 0
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn headers(pairs: &[(axum::http::HeaderName, &str)]) -> HeaderMap {
        let mut h = HeaderMap::new();
        for (k, v) in pairs {
            h.append(k.clone(), HeaderValue::from_str(v).unwrap());
        }
        h
    }

    #[test]
    fn basic_and_session_cookie() {
        let auth = Auth::new("s3cret:x".into());
        let basic = |user_pass: &str| {
            let enc = base64::engine::general_purpose::STANDARD.encode(user_pass);
            auth.basic(&headers(&[(AUTHORIZATION, &format!("Basic {enc}"))]))
        };
        assert_eq!(basic("anyone:s3cret:x"), Some(true));
        assert_eq!(basic(":s3cret:x"), Some(true));
        assert_eq!(basic("anyone:wrong"), Some(false));
        assert_eq!(basic("no-colon"), Some(false));
        assert_eq!(auth.basic(&headers(&[(AUTHORIZATION, "Bearer x")])), None);
        assert_eq!(auth.basic(&HeaderMap::new()), None);

        let token = auth.issue_session(AuthSession {
            username: "felipe".into(),
            display_name: "Felipe".into(),
            via_ldap: true,
        });
        assert_eq!(token.len(), 64);
        let cookie = auth.set_cookie(&token, true);
        let cookie = cookie.to_str().unwrap();
        assert!(cookie.ends_with("; Secure"), "{cookie}");
        assert!(cookie.contains("Max-Age="), "{cookie}");
        let pair = cookie.split(';').next().unwrap();
        let hdr = headers(&[(COOKIE, &format!("a=b; {pair}; c=d"))]);
        assert_eq!(auth.session_from_cookie(&hdr).unwrap().username, "felipe");
        assert!(auth
            .session_from_cookie(&headers(&[(COOKIE, "iremote_auth=nope")]))
            .is_none());
        assert!(auth.session_from_cookie(&HeaderMap::new()).is_none());
        // Different server instance doesn't trust old session token (non-predictable!)
        assert!(Auth::new("s3cret:x".into()).session_from_cookie(&hdr).is_none());
        // Logout revokes session immediately
        auth.revoke_cookie(&hdr);
        assert!(auth.session_from_cookie(&hdr).is_none());
    }
}
