//! Diagnóstico rápido de rede (Relay + LAN + DNS + IPs locais).
//!
//! Este módulo era parte da integração do iRemote Externo (RustDesk) e foi mantido
//! porque o diagnóstico é genérico e ajuda a validar o servidor iRemote (LAN e
//! fallback público via playit.gg).

use std::net::{IpAddr, Ipv4Addr, SocketAddr, UdpSocket};
use std::time::{Duration, Instant};

use serde::Serialize;

/// Resultado do diagnóstico rápido de rede (Relay + LAN + DNS).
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
