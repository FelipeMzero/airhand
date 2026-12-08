//! Integração com o cliente **iRemote Externo** (baseado no RustDesk, sem servidor próprio)
//! e diagnóstico rápido de rede (Relay + LAN + DNS).

use std::net::{IpAddr, Ipv4Addr, SocketAddr, UdpSocket};
use std::path::PathBuf;
use std::time::{Duration, Instant};

use serde::Serialize;
use tracing::{info, warn};

use crate::update;

/// Estado de instalação do cliente externo (iRemote Externo / RustDesk) neste Windows.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExternalAppStatus {
    pub installed: bool,
    pub path: Option<String>,
    pub variant: Option<&'static str>,
    pub release_url: String,
}

/// Resultado do diagnóstico rápido de rede (Configurações → Servidor).
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NetworkDiagnostics {
    pub server: String,
    pub relay_resolved: Option<String>,
    pub relay_reachable: bool,
    pub relay_rtt_ms: Option<u64>,
    pub lan_discovery_port: u16,
    pub lan_direct_port: Option<u16>,
    pub lan_peers_found: usize,
    pub local_ips: Vec<String>,
}

fn candidate_paths() -> Vec<(&'static str, PathBuf)> {
    let mut list = Vec::new();
    #[cfg(windows)]
    {
        for env_key in ["ProgramFiles", "ProgramFiles(x86)", "LOCALAPPDATA"] {
            if let Ok(base) = std::env::var(env_key) {
                let p = PathBuf::from(&base);
                list.push((
                    "iremote-externo",
                    p.join("iRemote Externo").join("iRemoteExterno.exe"),
                ));
                list.push((
                    "iremote-externo",
                    p.join("iRemote Externo").join("iremote-externo.exe"),
                ));
                list.push((
                    "iremote-externo",
                    p.join("iRemote Externo").join("rustdesk.exe"),
                ));
                list.push(("rustdesk", p.join("RustDesk").join("rustdesk.exe")));
            }
        }
        if let Ok(exe) = std::env::current_exe()
            && let Some(dir) = exe.parent()
        {
            list.push(("iremote-externo", dir.join("iRemoteExterno.exe")));
            list.push(("iremote-externo", dir.join("iremote-externo.exe")));
            list.push(("rustdesk", dir.join("rustdesk.exe")));
        }
    }
    list
}

fn find_external_exe() -> Option<(&'static str, PathBuf)> {
    candidate_paths()
        .into_iter()
        .find(|(_, path)| path.is_file())
}

fn release_url() -> String {
    let repo = update::REPO.unwrap_or("FelipeMzero/airhand");
    format!("https://github.com/{repo}/releases/latest")
}

/// Verifica se o iRemote Externo (ou RustDesk) está instalado neste computador.
pub fn status() -> ExternalAppStatus {
    match find_external_exe() {
        Some((variant, path)) => ExternalAppStatus {
            installed: true,
            path: Some(path.to_string_lossy().into_owned()),
            variant: Some(variant),
            release_url: release_url(),
        },
        None => ExternalAppStatus {
            installed: false,
            path: None,
            variant: None,
            release_url: release_url(),
        },
    }
}

/// Abre o aplicativo iRemote Externo (RustDesk) instalado, opcionalmente passando um ID remoto.
pub fn launch(peer_id: Option<String>) -> Result<(), String> {
    let Some((variant, exe)) = find_external_exe() else {
        return Err("iRemote Externo não está instalado neste computador.".to_string());
    };
    let mut cmd = std::process::Command::new(&exe);
    if let Some(id) = peer_id.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        // Sanitiza caracteres do ID remoto antes de passar ao processo filho.
        let clean: String = id
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '.')
            .collect();
        if !clean.is_empty() {
            cmd.arg("--connect").arg(clean);
        }
    }
    cmd.spawn()
        .map_err(|e| format!("Falha ao iniciar {variant} ({}): {e}", exe.display()))?;
    info!(variant, path = %exe.display(), "launched external remote app");
    Ok(())
}

/// Baixa e executa o instalador do **iRemote Externo** direto do último Release do GitHub
/// (`FelipeMzero/airhand`), validando o hash SHA-256 antes de executar.
pub fn install_latest() -> Result<String, String> {
    let repo = update::REPO.unwrap_or("FelipeMzero/airhand");
    let url = format!("https://api.github.com/repos/{repo}/releases/latest");
    let agent = ureq::Agent::config_builder()
        .https_only(true)
        .user_agent(format!("iRemote/{}", crate::config::VERSION))
        .timeout_connect(Some(Duration::from_secs(20)))
        .timeout_recv_response(Some(Duration::from_secs(30)))
        .timeout_per_read(Some(Duration::from_secs(60)))
        .tls_config(
            ureq::tls::TlsConfig::builder()
                .root_certs(ureq::tls::RootCerts::PlatformVerifier)
                .build(),
        )
        .build()
        .new_agent();

    let mut resp = agent
        .get(&url)
        .header("Accept", "application/vnd.github+json")
        .header("X-GitHub-Api-Version", "2022-11-28")
        .call()
        .map_err(|e| format!("Não foi possível consultar o GitHub Releases: {e}"))?;
    let body = resp
        .body_mut()
        .with_config()
        .limit(4 << 20)
        .read_to_string()
        .map_err(|e| format!("Falha ao ler resposta do GitHub: {e}"))?;
    let gh: update::GhRelease = serde_json::from_str(&body)
        .map_err(|e| format!("Resposta inválida do GitHub Releases: {e}"))?;

    let prefix = format!("https://github.com/{repo}/releases/download/");
    let asset = gh
        .assets
        .iter()
        .find(|a| {
            a.name.starts_with("iRemote-Externo_")
                && a.name.ends_with(".exe")
                && a.browser_download_url.starts_with(&prefix)
        })
        .ok_or_else(|| {
            format!(
                "O release {} ainda não possui o instalador iRemote-Externo (.exe). Abra a página de Releases para baixar.",
                gh.tag_name
            )
        })?;

    // Obtém SHA-256 esperado (digest da API do GitHub ou SHA256SUMS.txt).
    let expected_hex: Option<String> = asset
        .digest
        .as_deref()
        .and_then(|d| d.trim().strip_prefix("sha256:"))
        .map(|s| s.to_ascii_lowercase())
        .or_else(|| {
            let sums_asset = gh.assets.iter().find(|a| {
                a.name == "SHA256SUMS.txt" && a.browser_download_url.starts_with(&prefix)
            })?;
            let mut r = agent.get(&sums_asset.browser_download_url).call().ok()?;
            let text = r.body_mut().with_config().limit(1 << 20).read_to_string().ok()?;
            update::sum_of(&text, &asset.name).map(|b| airhand_link::secure::hex(&b))
        });

    let Some(expected_hex) = expected_hex else {
        return Err("SHA-256 do iRemote Externo ausente no Release; download bloqueado por segurança.".into());
    };

    let dir = std::env::temp_dir().join(format!("iremote-ext-{:016x}", rand::random::<u64>()));
    std::fs::create_dir_all(&dir).map_err(|e| format!("Falha ao criar pasta temporária: {e}"))?;
    let dest = dir.join(&asset.name);

    let dl = agent
        .get(&asset.browser_download_url)
        .call()
        .map_err(|e| format!("Falha ao baixar {}: {e}", asset.name))?;
    let mut reader = dl.into_body().into_reader();
    let mut file =
        std::fs::File::create(&dest).map_err(|e| format!("Falha ao salvar instalador: {e}"))?;
    use sha2::{Digest, Sha256};
    use std::io::{Read, Write};
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; 64 * 1024];
    loop {
        let n = reader
            .read(&mut buf)
            .map_err(|e| format!("Download interrompido: {e}"))?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
        file.write_all(&buf[..n])
            .map_err(|e| format!("Erro ao gravar arquivo: {e}"))?;
    }
    file.sync_all().map_err(|e| format!("Erro ao sincronizar arquivo: {e}"))?;
    drop(file);

    let got_hex = airhand_link::secure::hex(&hasher.finalize());
    if got_hex != expected_hex {
        let _ = std::fs::remove_dir_all(&dir);
        warn!("iRemote Externo SHA-256 mismatch");
        return Err("Arquivo corrompido: o SHA-256 não confere com o Release oficial.".into());
    }

    std::process::Command::new(&dest)
        .spawn()
        .map_err(|e| format!("Falha ao executar instalador do iRemote Externo: {e}"))?;
    Ok(gh.tag_name)
}

/// Executa diagnóstico rápido de rede (DNS + Relay + Descoberta LAN + IPs locais).
pub async fn diagnose(lan_direct_port: Option<u16>) -> NetworkDiagnostics {
    let link = crate::config::watch_link().borrow().clone();
    let server = link.server.clone();
    let local_ips = tokio::task::spawn_blocking(airhand_link::direct::local_ips)
        .await
        .unwrap_or_default();

    // Testa resolução DNS e alcançabilidade básica UDP/TCP para o servidor configurado.
    let started = Instant::now();
    let resolved = tokio::time::timeout(
        Duration::from_secs(3),
        tokio::net::lookup_host(server.as_str()),
    )
    .await
    .ok()
    .and_then(|r| r.ok())
    .and_then(|mut it| it.next());

    let (relay_reachable, relay_rtt_ms) = if let Some(addr) = resolved {
        let ok = tokio::task::spawn_blocking(move || {
            let bind_addr = match addr.ip() {
                IpAddr::V4(_) => SocketAddr::from((Ipv4Addr::UNSPECIFIED, 0)),
                IpAddr::V6(_) => SocketAddr::from((std::net::Ipv6Addr::UNSPECIFIED, 0)),
            };
            UdpSocket::bind(bind_addr)
                .and_then(|s| s.connect(addr))
                .is_ok()
        })
        .await
        .unwrap_or(false);
        (ok, Some(started.elapsed().as_millis() as u64))
    } else {
        (false, None)
    };

    let lan_peers = airhand_link::lan::discover("", Duration::from_millis(450)).await;

    NetworkDiagnostics {
        server,
        relay_resolved: resolved.map(|a| a.to_string()),
        relay_reachable,
        relay_rtt_ms,
        lan_discovery_port: airhand_link::lan::DISCOVERY_PORT,
        lan_direct_port,
        lan_peers_found: lan_peers.len(),
        local_ips,
    }
}
