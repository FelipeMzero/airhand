import type { HostDirectoryEntry } from "./api.ts";

export const SELF_CONNECT_ERROR = "Você não pode buscar ou conectar na própria estação.";

function stripPort(target: string): string {
  const trimmed = target.trim();
  if (!trimmed) return "";
  // Bracketed IPv6, e.g. [::1]:4435
  if (trimmed.startsWith("[")) {
    const end = trimmed.indexOf("]");
    if (end > 0) return trimmed.slice(1, end);
  }
  // Bare IPv6 (e.g. ::1)
  if ((trimmed.match(/:/g)?.length ?? 0) > 1) return trimmed;
  const colon = trimmed.lastIndexOf(":");
  if (colon > 0 && /^\d+$/.test(trimmed.slice(colon + 1))) {
    return trimmed.slice(0, colon);
  }
  return trimmed;
}

function isLoopbackHost(host: string): boolean {
  const lower = host.toLowerCase();
  return (
    lower === "localhost" ||
    lower === "::1" ||
    lower === "0.0.0.0" ||
    lower === "127.0.0.1" ||
    lower.startsWith("127.")
  );
}

function matchesHostname(host: string, ownHostname?: string | null): boolean {
  const own = ownHostname?.trim().toLowerCase();
  if (!own) return false;
  const lower = host.toLowerCase();
  return lower === own || lower.startsWith(`${own}.`);
}

function matchesLocalIp(host: string, ownLocalIps?: readonly string[] | null): boolean {
  if (!ownLocalIps || ownLocalIps.length === 0) return false;
  const lower = host.toLowerCase();
  return ownLocalIps.some((ip) => ip.trim().toLowerCase() === lower);
}

function isSelfHostOrIp(
  host: string,
  ownHostname?: string | null,
  ownLocalIps?: readonly string[] | null,
): boolean {
  return (
    isLoopbackHost(host) ||
    matchesHostname(host, ownHostname) ||
    matchesLocalIp(host, ownLocalIps)
  );
}

export function isSelfHostEntry(
  entry: Pick<HostDirectoryEntry, "code" | "name"> & {
    localIps?: readonly string[];
    peerIp?: string;
    lanAddr?: string | null;
  },
  ownCode?: string | null,
  ownHostname?: string | null,
  ownLocalIps?: readonly string[] | null,
): boolean {
  const cleanOwnCode = ownCode?.trim();
  if (cleanOwnCode && entry.code > 0) {
    if (String(entry.code).padStart(6, "0") === cleanOwnCode) return true;
  }
  const entryHost = entry.name.trim();
  if (entryHost && isSelfHostOrIp(entryHost, ownHostname, ownLocalIps)) return true;
  if (entry.peerIp && isSelfHostOrIp(stripPort(entry.peerIp), ownHostname, ownLocalIps)) return true;
  if (entry.lanAddr && isSelfHostOrIp(stripPort(entry.lanAddr), ownHostname, ownLocalIps)) return true;
  if (entry.localIps?.some((ip) => isSelfHostOrIp(stripPort(ip), ownHostname, ownLocalIps))) return true;
  return false;
}

export function isSelfInternalQuery(
  query: string,
  ownCode?: string | null,
  ownHostname?: string | null,
  ownLocalIps?: readonly string[] | null,
): boolean {
  const trimmed = query.trim();
  if (!trimmed) return false;
  const bare = trimmed.replace(/\s+/g, "");
  const cleanOwnCode = ownCode?.trim();
  if (cleanOwnCode && bare === cleanOwnCode) return true;

  const host = stripPort(trimmed);
  if (!host) return false;
  return isSelfHostOrIp(host, ownHostname, ownLocalIps);
}

export function isSelfSavedDevice(
  device: { code: string; name?: string | null },
  ownCode?: string | null,
  ownHostname?: string | null,
  ownLocalIps?: readonly string[] | null,
): boolean {
  if (isSelfInternalQuery(device.code, ownCode, ownHostname, ownLocalIps)) return true;
  if (device.name && isSelfInternalQuery(device.name, ownCode, ownHostname, ownLocalIps)) return true;
  return false;
}

export function isSelfExternalTarget(
  target: string,
  ownDeviceId?: string | null,
  ownHostname?: string | null,
  ownLocalIps?: readonly string[] | null,
): boolean {
  const trimmed = target.trim();
  if (!trimmed) return false;
  const cleanTarget = trimmed.replace(/\s+/g, "");
  const cleanSelf = ownDeviceId?.replace(/\s+/g, "").trim();
  if (cleanSelf && cleanTarget.toLowerCase() === cleanSelf.toLowerCase()) {
    return true;
  }
  const host = stripPort(trimmed);
  if (!host) return false;
  return isSelfHostOrIp(host, ownHostname, ownLocalIps);
}

export function isSelfExternalPeer(
  peer: { id: string; alias?: string | null },
  ownDeviceId?: string | null,
  ownHostname?: string | null,
  ownLocalIps?: readonly string[] | null,
): boolean {
  if (isSelfExternalTarget(peer.id, ownDeviceId, ownHostname, ownLocalIps)) return true;
  if (peer.alias && isSelfExternalTarget(peer.alias, ownDeviceId, ownHostname, ownLocalIps)) {
    return true;
  }
  return false;
}
