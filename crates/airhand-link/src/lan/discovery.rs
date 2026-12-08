//! Descoberta local de computadores iRemote na rede (LAN) sem precisar do servidor relay.

use std::collections::HashSet;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::sync::Arc;
use std::time::Duration;

use airhand_proto::minicbor::{self, Decode, Encode};
use serde::{Deserialize, Serialize};
use socket2::{Domain, Protocol, Socket, Type};
use tokio::net::UdpSocket;
use tracing::{debug, info, warn};

/// Porta UDP padrão de descoberta local (broadcast / multicast / unicast).
pub const DISCOVERY_PORT: u16 = 4434;

/// Grupo multicast IPv4 local (`239.255.'I'.'R'`) para descoberta em sub-rede.
pub const MULTICAST_ADDR: Ipv4Addr = Ipv4Addr::new(239, 255, 73, 82);

const MAGIC: &str = "iremote-lan-v1";
const MAX_PACKET: usize = 4096;

/// Informações públicas de um host iRemote descoberto diretamente na rede local.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LanHostInfo {
    pub hostname: String,
    #[serde(default)]
    pub dns_name: String,
    pub os: String,
    #[serde(default)]
    pub username: String,
    #[serde(default)]
    pub station: String,
    #[serde(default)]
    pub session_id: Option<u32>,
    #[serde(default)]
    pub code: Option<u32>,
    #[serde(default)]
    pub local_ips: Vec<String>,
    /// Porta UDP/QUIC onde este host aceita conexões diretas LAN.
    pub lan_port: u16,
    /// Endereço `ip:porta` preenchido pelo controlador a partir do remetente UDP.
    #[serde(default)]
    pub addr: String,
    /// Prefixo (16 hex) da chave pública X25519 do host para deduplicação.
    #[serde(default)]
    pub host_key_fp: String,
}

#[derive(Encode, Decode, Debug)]
#[cbor(map)]
struct ProbePacket {
    #[n(0)]
    magic: String,
    #[n(1)]
    nonce: u64,
}

#[derive(Encode, Decode, Debug)]
#[cbor(map)]
struct BeaconPacket {
    #[n(0)]
    magic: String,
    #[n(1)]
    nonce: u64,
    #[n(2)]
    hostname: String,
    #[n(3)]
    dns_name: String,
    #[n(4)]
    os: String,
    #[n(5)]
    username: String,
    #[n(6)]
    station: String,
    #[n(7)]
    session_id: Option<u32>,
    #[n(8)]
    code: Option<u32>,
    #[n(9)]
    local_ips: Vec<String>,
    #[n(10)]
    lan_port: u16,
    #[n(11)]
    host_key_fp: String,
}

fn bind_reusable_udp(port: u16) -> std::io::Result<UdpSocket> {
    let sock = Socket::new(Domain::IPV4, Type::DGRAM, Some(Protocol::UDP))?;
    let _ = sock.set_reuse_address(true);
    #[cfg(unix)]
    let _ = sock.set_reuse_port(true);
    let _ = sock.set_broadcast(true);
    sock.set_nonblocking(true)?;
    let addr = SocketAddr::from((Ipv4Addr::UNSPECIFIED, port));
    sock.bind(&addr.into())?;
    UdpSocket::from_std(sock.into())
}

/// Executa o respondedor UDP de descoberta LAN no host.
///
/// Responde a consultas broadcast/multicast/unicast com os metadados públicos do host.
pub async fn serve_discovery(
    port: u16,
    info_fn: Arc<dyn Fn() -> LanHostInfo + Send + Sync>,
) {
    let socket = match bind_reusable_udp(port) {
        Ok(s) => s,
        Err(e) => {
            warn!(port, "LAN discovery responder unavailable: {e}");
            return;
        }
    };
    if let Err(e) = socket.join_multicast_v4(MULTICAST_ADDR, Ipv4Addr::UNSPECIFIED) {
        debug!("LAN discovery multicast join skipped: {e}");
    }
    info!(port, "LAN discovery responder listening");
    let mut buf = [0u8; MAX_PACKET];
    loop {
        let Ok((n, from)) = socket.recv_from(&mut buf).await else {
            tokio::time::sleep(Duration::from_millis(100)).await;
            continue;
        };
        let Ok(probe) = minicbor::decode::<ProbePacket>(&buf[..n]) else {
            continue;
        };
        if probe.magic != MAGIC {
            continue;
        }
        let info = info_fn();
        if info.lan_port == 0 {
            continue;
        }
        let reply = BeaconPacket {
            magic: MAGIC.to_string(),
            nonce: probe.nonce,
            hostname: info.hostname,
            dns_name: info.dns_name,
            os: info.os,
            username: info.username,
            station: info.station,
            session_id: info.session_id,
            code: info.code,
            local_ips: info.local_ips,
            lan_port: info.lan_port,
            host_key_fp: info.host_key_fp,
        };
        if let Ok(encoded) = minicbor::to_vec(&reply) {
            let _ = socket.send_to(&encoded, from).await;
        }
    }
}

/// Descobre hosts iRemote na rede local usando a porta padrão [`DISCOVERY_PORT`].
pub async fn discover(query: &str, timeout: Duration) -> Vec<LanHostInfo> {
    discover_on_port(query, DISCOVERY_PORT, timeout).await
}

/// Descobre hosts iRemote na rede local via broadcast/multicast e probe unicast por IP/hostname.
pub async fn discover_on_port(
    query: &str,
    discovery_port: u16,
    timeout: Duration,
) -> Vec<LanHostInfo> {
    let Ok(socket) = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).await else {
        return Vec::new();
    };
    let _ = socket.set_broadcast(true);
    let nonce: u64 = rand::random();
    let probe = ProbePacket {
        magic: MAGIC.to_string(),
        nonce,
    };
    let Ok(payload) = minicbor::to_vec(&probe) else {
        return Vec::new();
    };

    let mut targets: Vec<SocketAddr> = Vec::new();
    targets.push(SocketAddr::from((Ipv4Addr::BROADCAST, discovery_port)));
    targets.push(SocketAddr::from((MULTICAST_ADDR, discovery_port)));

    // Broadcast direcionado por interface IPv4 ativa (funciona melhor no Windows multi-NIC).
    if let Ok(ifaces) = if_addrs::get_if_addrs() {
        for iface in ifaces {
            if iface.is_loopback() {
                continue;
            }
            if let if_addrs::IfAddr::V4(v4) = iface.addr {
                let ip = u32::from(v4.ip);
                let mask = u32::from(v4.netmask);
                if mask != 0 && mask != u32::MAX {
                    let bcast = Ipv4Addr::from(ip | !mask);
                    targets.push(SocketAddr::from((bcast, discovery_port)));
                }
            }
        }
    }
    // Também testa loopback para descoberta local/testes na própria máquina.
    targets.push(SocketAddr::from((Ipv4Addr::LOCALHOST, discovery_port)));

    // Se o usuário digitou IP ou hostname, envia probe unicast direto (funciona inclusive entre VLANs roteadas).
    let trimmed = query.trim();
    if !trimmed.is_empty() {
        let host_token = trimmed
            .split_whitespace()
            .next()
            .unwrap_or(trimmed)
            .split(':')
            .next()
            .unwrap_or(trimmed);
        if let Ok(IpAddr::V4(ip)) = host_token.parse::<IpAddr>() {
            targets.push(SocketAddr::from((ip, discovery_port)));
        } else if !host_token.is_empty()
            && host_token.len() <= 253
            && host_token
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '.' | '_'))
        {
            if let Ok(Ok(addrs)) = tokio::time::timeout(
                Duration::from_millis(250),
                tokio::net::lookup_host((host_token, discovery_port)),
            )
            .await
            {
                for addr in addrs {
                    if let SocketAddr::V4(v4) = addr {
                        targets.push(SocketAddr::V4(v4));
                    }
                }
            }
        }
    }

    let mut unique_targets = HashSet::new();
    for target in targets {
        if unique_targets.insert(target) {
            let _ = socket.send_to(&payload, target).await;
        }
    }

    let mut out = Vec::new();
    let mut seen = HashSet::new();
    let mut buf = [0u8; MAX_PACKET];
    let deadline = tokio::time::Instant::now() + timeout;

    loop {
        let now = tokio::time::Instant::now();
        if now >= deadline {
            break;
        }
        let remaining = deadline - now;
        match tokio::time::timeout(remaining, socket.recv_from(&mut buf)).await {
            Ok(Ok((n, from))) => {
                let Ok(beacon) = minicbor::decode::<BeaconPacket>(&buf[..n]) else {
                    continue;
                };
                if beacon.magic != MAGIC || beacon.nonce != nonce || beacon.lan_port == 0 {
                    continue;
                }
                let peer_ip = from.ip().to_canonical();
                let addr = format!("{peer_ip}:{}", beacon.lan_port);
                let dedup_key = (
                    beacon.host_key_fp.clone(),
                    beacon.session_id,
                    beacon.lan_port,
                    beacon.hostname.to_ascii_lowercase(),
                );
                if !seen.insert(dedup_key) {
                    continue;
                }
                let mut local_ips = beacon.local_ips;
                let peer_ip_str = peer_ip.to_string();
                if !peer_ip.is_loopback() && !local_ips.contains(&peer_ip_str) {
                    local_ips.insert(0, peer_ip_str);
                }
                let host = LanHostInfo {
                    hostname: beacon.hostname,
                    dns_name: beacon.dns_name,
                    os: beacon.os,
                    username: beacon.username,
                    station: beacon.station,
                    session_id: beacon.session_id,
                    code: beacon.code,
                    local_ips,
                    lan_port: beacon.lan_port,
                    addr,
                    host_key_fp: beacon.host_key_fp,
                };
                if matches_query(&host, trimmed) {
                    out.push(host);
                }
            }
            Ok(Err(_)) | Err(_) => break,
        }
    }

    out.sort_by(|a, b| {
        a.hostname
            .to_ascii_lowercase()
            .cmp(&b.hostname.to_ascii_lowercase())
            .then_with(|| a.session_id.cmp(&b.session_id))
    });
    out
}

fn matches_query(host: &LanHostInfo, query: &str) -> bool {
    if query.is_empty() {
        return true;
    }
    let code_str = host.code.map(|c| format!("{c:06}")).unwrap_or_default();
    let mut hay = String::new();
    for part in [
        host.hostname.as_str(),
        host.dns_name.as_str(),
        host.os.as_str(),
        host.username.as_str(),
        host.station.as_str(),
        host.addr.as_str(),
        code_str.as_str(),
    ] {
        if !part.is_empty() {
            hay.push_str(&part.to_ascii_lowercase());
            hay.push(' ');
        }
    }
    for ip in &host.local_ips {
        hay.push_str(&ip.to_ascii_lowercase());
        hay.push(' ');
    }
    query
        .split_whitespace()
        .all(|tok| hay.contains(&tok.to_ascii_lowercase()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn lan_discovery_finds_local_responder_and_filters_by_query() {
        let sock = bind_reusable_udp(0).unwrap();
        let port = sock.local_addr().unwrap().port();
        drop(sock);

        let info = Arc::new(|| LanHostInfo {
            hostname: "PC-RECEPCAO-01".into(),
            dns_name: "pc-recepcao-01.hrmj.local".into(),
            os: "windows".into(),
            username: "maria.silva".into(),
            station: "Console".into(),
            session_id: Some(1),
            code: Some(654321),
            local_ips: vec!["10.172.2.88".into()],
            lan_port: 4435,
            addr: String::new(),
            host_key_fp: "0123456789abcdef".into(),
        });

        let task = tokio::spawn(serve_discovery(port, info));
        tokio::time::sleep(Duration::from_millis(50)).await;

        let found = discover_on_port("10.172.2.88", port, Duration::from_millis(250)).await;
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].hostname, "PC-RECEPCAO-01");
        assert_eq!(found[0].lan_port, 4435);
        assert!(found[0].addr.ends_with(":4435"));

        let by_name = discover_on_port("recepcao", port, Duration::from_millis(250)).await;
        assert_eq!(by_name.len(), 1);

        let miss = discover_on_port("inexistente-xyz", port, Duration::from_millis(180)).await;
        assert!(miss.is_empty());

        task.abort();
    }
}
