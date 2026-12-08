// Mesclagem inteligente entre computadores descobertos localmente na LAN (sem servidor)
// e entradas retornadas pelo Servidor / Active Directory.
import type { HostDirectoryEntry, LanHostInfo } from "./api";

/** Converte um host descoberto via LAN para o mesmo formato de entrada de diretório. */
export function lanToDirectoryEntry(lan: LanHostInfo): HostDirectoryEntry {
  const ip = lan.addr.split(":")[0] || lan.localIps[0] || "";
  return {
    code: lan.code ?? 0,
    name: lan.hostname || ip,
    os: lan.os || "Windows",
    localIps: lan.localIps.length ? lan.localIps : ip ? [ip] : [],
    sessionId: lan.sessionId,
    station: lan.station,
    username: lan.username,
    peerIp: ip,
    sessions: 0,
    dnsName: lan.dnsName || undefined,
    lanDirect: true,
    lanAddr: lan.addr,
  };
}

/**
 * Unifica máquinas descobertas localmente na LAN com entradas do Servidor/AD:
 * - Quando a mesma máquina aparece nas duas fontes, enriquece com os dados do AD (nome completo,
 *   setor/OU, código fixo) mantendo `lanDirect = true` e `lanAddr` para conexão direta ultra-rápida.
 * - Máquinas encontradas somente na LAN aparecem normalmente mesmo com o servidor offline.
 */
export function mergeDirectoryWithLan(
  serverEntries: HostDirectoryEntry[],
  lanHosts: LanHostInfo[],
): HostDirectoryEntry[] {
  const merged = serverEntries.map((e) => ({ ...e }));

  const findMatch = (lan: LanHostInfo): HostDirectoryEntry | undefined => {
    const lanIp = (lan.addr.split(":")[0] || "").toLowerCase();
    const lanHost = lan.hostname.trim().toLowerCase();
    return merged.find((s) => {
      if (lan.code && s.code === lan.code) return true;
      const sameSession =
        lan.sessionId === null || s.sessionId === null || lan.sessionId === s.sessionId;
      if (!sameSession) return false;
      if (lanHost && s.name.trim().toLowerCase() === lanHost) return true;
      if (
        lanIp &&
        (s.peerIp.toLowerCase() === lanIp ||
          s.localIps.some((ip) => ip.toLowerCase() === lanIp))
      ) {
        return true;
      }
      return false;
    });
  };

  for (const lan of lanHosts) {
    const existing = findMatch(lan);
    if (existing) {
      existing.lanDirect = true;
      existing.lanAddr = lan.addr;
      if (!existing.dnsName && lan.dnsName) existing.dnsName = lan.dnsName;
      if (!existing.username && lan.username) existing.username = lan.username;
      if (!existing.station && lan.station) existing.station = lan.station;
    } else {
      merged.push(lanToDirectoryEntry(lan));
    }
  }

  return merged;
}
