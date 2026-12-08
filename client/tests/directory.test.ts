import assert from "node:assert/strict";
import { describe, it } from "node:test";
import { lanToDirectoryEntry, mergeDirectoryWithLan } from "../src/lib/directory.ts";
import type { HostDirectoryEntry, LanHostInfo } from "../src/lib/api.ts";

describe("LAN + AD directory merging", () => {
  it("enriches LAN-discovered hosts with AD metadata when present on both", () => {
    const serverEntries: HostDirectoryEntry[] = [
      {
        code: 654321,
        name: "PC-RECEPCAO-01",
        os: "Windows 11",
        localIps: ["10.172.2.88"],
        sessionId: 1,
        station: "Console",
        username: "maria.silva",
        peerIp: "10.172.2.88",
        sessions: 0,
        displayName: "Maria Silva",
        department: "Recepção",
        dnsName: "pc-recepcao-01.hrmj.local",
      },
    ];
    const lanHosts: LanHostInfo[] = [
      {
        hostname: "PC-RECEPCAO-01",
        dnsName: "pc-recepcao-01.hrmj.local",
        os: "Windows 11",
        username: "maria.silva",
        station: "Console",
        sessionId: 1,
        code: 654321,
        localIps: ["10.172.2.88"],
        lanPort: 4435,
        addr: "10.172.2.88:4435",
        hostKeyFp: "0123456789abcdef",
      },
      {
        hostname: "PC-OFFLINE-SERVER",
        dnsName: "pc-offline-server",
        os: "Windows 10",
        username: "joao",
        station: "Console",
        sessionId: 1,
        code: null,
        localIps: ["10.172.2.99"],
        lanPort: 4435,
        addr: "10.172.2.99:4435",
        hostKeyFp: "fedcba9876543210",
      },
    ];

    const merged = mergeDirectoryWithLan(serverEntries, lanHosts);
    assert.equal(merged.length, 2);
    assert.equal(merged[0].lanDirect, true);
    assert.equal(merged[0].lanAddr, "10.172.2.88:4435");
    assert.equal(merged[0].displayName, "Maria Silva");
    assert.equal(merged[0].department, "Recepção");

    assert.equal(merged[1].name, "PC-OFFLINE-SERVER");
    assert.equal(merged[1].lanDirect, true);
    assert.equal(merged[1].lanAddr, "10.172.2.99:4435");
    assert.equal(merged[1].code, 0);
  });

  it("converts standalone LAN host without code cleanly", () => {
    const entry = lanToDirectoryEntry({
      hostname: "LAB-02",
      dnsName: "",
      os: "Windows 11",
      username: "",
      station: "",
      sessionId: null,
      code: null,
      localIps: [],
      lanPort: 4435,
      addr: "192.168.10.20:4435",
      hostKeyFp: "abcd",
    });
    assert.equal(entry.peerIp, "192.168.10.20");
    assert.deepEqual(entry.localIps, ["192.168.10.20"]);
    assert.equal(entry.lanDirect, true);
    assert.equal(entry.lanAddr, "192.168.10.20:4435");
  });
});
