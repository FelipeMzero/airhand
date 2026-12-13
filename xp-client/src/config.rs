use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use airhand_link::host::PairingState;
use airhand_link::net::{LinkConfig, Trust, TrustStore};
use airhand_link::secure::{Identity, hex, unhex32};
use airhand_proto::signal::{HostMeta, Reclaim};

pub const VERSION: &str = env!("CARGO_PKG_VERSION");

const DEFAULT_SERVER: &str = match option_env!("AIRHAND_SERVER") {
    Some(s) if !s.is_empty() => s,
    _ => "10.172.2.181:4433",
};

const DEFAULT_FP: &str = match option_env!("AIRHAND_SERVER_FP") {
    Some(s) if !s.is_empty() => s,
    _ => "98882041809c7cb51de34902a81c2d67b039d122cec9163fe85c629bf0e617d2",
};

#[derive(Clone)]
pub struct XpConfig {
    pub server: String,
    pub fingerprint: Option<[u8; 32]>,
    pub identity: [u8; 32],
    pub reclaim: Option<Reclaim>,
    pub pairing: PairingState,
}

static STATE: Mutex<Option<XpConfig>> = Mutex::new(None);

fn config_path() -> PathBuf {
    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent()
    {
        return dir.join("iremote-xp.ini");
    }
    PathBuf::from("iremote-xp.ini")
}

fn parse_fp(raw: &str) -> Option<[u8; 32]> {
    let clean: String = raw.chars().filter(|c| c.is_ascii_hexdigit()).collect();
    unhex32(&clean)
}

fn unhex16(raw: &str) -> Option<[u8; 16]> {
    if raw.len() != 32 {
        return None;
    }
    let mut out = [0u8; 16];
    for (i, slot) in out.iter_mut().enumerate() {
        *slot = u8::from_str_radix(&raw[i * 2..i * 2 + 2], 16).ok()?;
    }
    Some(out)
}

fn load_map() -> HashMap<String, String> {
    let mut map = HashMap::new();
    let Ok(text) = fs::read_to_string(config_path()) else {
        return map;
    };
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') || line.starts_with(';') {
            continue;
        }
        if let Some((k, v)) = line.split_once('=') {
            map.insert(k.trim().to_string(), v.trim().to_string());
        }
    }
    map
}

fn write_map(cfg: &XpConfig) {
    let mut lines = Vec::new();
    lines.push("# iRemote XP — Configuracao local".to_string());
    lines.push(format!("server={}", cfg.server));
    if let Some(fp) = cfg.fingerprint {
        lines.push(format!("fingerprint={}", hex(&fp)));
    }
    lines.push(format!("identity={}", hex(&cfg.identity)));
    if let Some(r) = &cfg.reclaim {
        lines.push(format!("reclaim_code={}", r.code));
        lines.push(format!("reclaim_secret={}", hex(&r.secret)));
    }
    lines.push(format!("pairing_code={}", cfg.pairing.code));
    lines.push(format!("pairing_locked={}", cfg.pairing.locked));
    let _ = fs::write(config_path(), lines.join("\r\n") + "\r\n");
}

pub fn load() -> XpConfig {
    let mut guard = STATE.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(c) = &*guard {
        return c.clone();
    }
    let map = load_map();
    let server = map
        .get("server")
        .filter(|s| !s.is_empty())
        .cloned()
        .unwrap_or_else(|| DEFAULT_SERVER.to_string());
    let fingerprint = map
        .get("fingerprint")
        .and_then(|s| parse_fp(s))
        .or_else(|| parse_fp(DEFAULT_FP));
    let identity = map
        .get("identity")
        .and_then(|s| unhex32(s))
        .unwrap_or_else(|| *Identity::generate().private());
    let reclaim = match (
        map.get("reclaim_code").and_then(|s| s.parse::<u32>().ok()),
        map.get("reclaim_secret").and_then(|s| unhex16(s)),
    ) {
        (Some(code), Some(secret)) => Some(Reclaim { code, secret }),
        _ => None,
    };
    let pairing_code = map.get("pairing_code").cloned().unwrap_or_default();
    let pairing_locked = map
        .get("pairing_locked")
        .is_some_and(|v| v.eq_ignore_ascii_case("true"));

    let cfg = XpConfig {
        server,
        fingerprint,
        identity,
        reclaim,
        pairing: PairingState {
            code: pairing_code,
            locked: pairing_locked,
            paired: Vec::new(),
        },
    };
    write_map(&cfg);
    *guard = Some(cfg.clone());
    cfg
}

pub fn update_reclaim(reclaim: Option<Reclaim>) {
    let mut guard = STATE.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(cfg) = guard.as_mut() {
        cfg.reclaim = reclaim;
        write_map(cfg);
    }
}

pub fn update_pairing(pairing: PairingState) {
    let mut guard = STATE.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(cfg) = guard.as_mut() {
        cfg.pairing = pairing;
        write_map(cfg);
    }
}

struct IniTrustStore;

impl TrustStore for IniTrustStore {
    fn load(&self, _server: &str) -> Option<[u8; 32]> {
        load().fingerprint
    }

    fn save(&self, _server: &str, fp: [u8; 32]) {
        let mut guard = STATE.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(cfg) = guard.as_mut() {
            cfg.fingerprint = Some(fp);
            write_map(cfg);
        }
    }
}

pub fn hostname() -> String {
    std::env::var("COMPUTERNAME").unwrap_or_else(|_| "WINXP-HOST".to_string())
}

pub fn link_config() -> LinkConfig {
    let cfg = load();
    let trust = match cfg.fingerprint {
        Some(fp) => Trust::Pinned(fp),
        None => Trust::FirstUse(Arc::new(IniTrustStore)),
    };
    LinkConfig {
        server: cfg.server,
        fallback_servers: Vec::new(),
        trust,
        name: hostname(),
        os: "Windows XP (x86 Legado)".to_string(),
        host_meta: HostMeta::default(),
    }
}
