//! Descoberta e conexão direta em rede local (LAN) sem depender do servidor relay.
//!
//! * [`discovery`]: descoberta de hosts iRemote na LAN via UDP broadcast/multicast e probe
//!   unicast por IP ou hostname (DNS/NetBIOS local) na porta padrão `4434/udp`.
//! * [`transport`]: transporte QUIC direto (porta padrão `4435/udp`, com fallback dinâmico para
//!   múltiplas estações RDS no mesmo Windows Server), executando a mesma criptografia ponta a
//!   ponta Noise + SPAKE2 + aceite interativo / senha local da sessão principal.

pub mod discovery;
pub mod transport;

pub use discovery::{
    DISCOVERY_PORT, LanHostInfo, MULTICAST_ADDR, discover, discover_on_port, serve_discovery,
};
pub use transport::{DIRECT_PORT, DirectGrant, LanServer, connect_direct_quic};
