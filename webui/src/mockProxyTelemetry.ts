/**
 * Synthetic traffic, active connections, connectivity matrix, egress IP, and diagnostics
 * builders for browser preview and schema contract tests.
 */

import type {
  ConnectivityTestResponse,
  DiagnosticsResponse,
  EgressIpResponse,
  ListConnectionsParams,
  ListConnectionsResponse,
  ProxyConnectionItem,
  ProxyTrafficResponse,
} from './types.ts';

export function createInitialMockConnections(): ProxyConnectionItem[] {
  return [
    {
      id: 'conn-001',
      host: 'connectivitycheck.gstatic.com:443',
      network: 'tcp',
      rule: 'DOMAIN-SUFFIX(gstatic.com)',
      chains: ['东京 IEPL-01', '节点选择'],
      upload: 2_048,
      download: 8_192,
      start: '2026-01-01T00:00:00Z',
    },
    {
      id: 'conn-002',
      host: 'mtalk.google.com:5228',
      network: 'tcp',
      rule: 'DOMAIN-SUFFIX(google.com)',
      chains: ['香港 BGP-02', '节点选择'],
      upload: 12_800,
      download: 49_152,
      start: '2026-01-01T00:00:05Z',
    },
    {
      id: 'conn-003',
      host: 'api.github.com:443',
      network: 'tcp',
      rule: 'DOMAIN-SUFFIX(github.com)',
      chains: ['东京 IEPL-01', '节点选择'],
      upload: 42_100,
      download: 318_400,
      start: '2026-01-01T00:00:12Z',
    },
    {
      id: 'conn-004',
      host: 'dns.example.invalid:53',
      network: 'udp',
      rule: 'MATCH',
      chains: ['DIRECT'],
      upload: 512,
      download: 1_024,
      start: '2026-01-01T00:00:19Z',
    },
  ];
}

export function buildMockTraffic(
  running: boolean,
  activeConnections: number,
  tick: number,
): ProxyTrafficResponse {
  if (!running) {
    return {
      upBps: 0,
      downBps: 0,
      upTotal: 1_048_576,
      downTotal: 16_777_216,
      activeConnections: 0,
    };
  }
  const wave = (tick % 7) + 1;
  return {
    upBps: 8_192 + wave * 2_048,
    downBps: 131_072 + wave * 65_536,
    upTotal: 1_048_576 + tick * 16_384,
    downTotal: 16_777_216 + tick * 262_144,
    activeConnections,
  };
}

export function filterMockConnections(
  allConnections: readonly ProxyConnectionItem[],
  running: boolean,
  params: ListConnectionsParams | undefined,
): ListConnectionsResponse {
  if (!running) {
    return {
      uploadTotal: 0,
      downloadTotal: 0,
      totalCount: 0,
      connections: [],
    };
  }
  const needle = typeof params?.search === 'string' ? params.search.trim().toLowerCase() : '';
  const limit =
    typeof params?.limit === 'number' && Number.isFinite(params.limit) && params.limit > 0
      ? Math.floor(params.limit)
      : 100;

  const matched = needle
    ? allConnections.filter(
        (item) =>
          item.host.toLowerCase().includes(needle) ||
          item.rule.toLowerCase().includes(needle) ||
          item.chains.some((c) => c.toLowerCase().includes(needle)),
      )
    : allConnections;

  let uploadTotal = 0;
  let downloadTotal = 0;
  for (const item of allConnections) {
    uploadTotal += item.upload;
    downloadTotal += item.download;
  }

  return {
    uploadTotal,
    downloadTotal,
    totalCount: matched.length,
    connections: matched.slice(0, limit).map((item) => ({
      ...item,
      chains: [...item.chains],
    })),
  };
}

export function buildMockDiagnostics(
  running: boolean,
  ipv6Enabled: boolean,
  mixedPort = 7890,
): DiagnosticsResponse {
  return {
    checkedAtMs: Date.now(),
    items: [
      {
        id: 'private_dns',
        status: 'ok',
        summary: 'Private DNS is opportunistic (cleanly downgraded to port 53)',
      },
      {
        id: 'routing_rule',
        status: running ? 'ok' : 'warn',
        summary: running
          ? 'TUN policy routing active (pref 9000 -> table 2024)'
          : 'Proxy core is stopped',
        detail: `tun_up=${running}, v4_pref9000=${running}, v6_pref9000=${running}, ipv6_cfg=${ipv6Enabled}`,
      },
      {
        id: 'geodata',
        status: 'ok',
        summary: 'GeoIP & GeoSite databases ready (geoip.dat / geosite.dat)',
      },
      {
        id: 'dns_hijack',
        status: running ? 'ok' : 'warn',
        summary: running
          ? 'DNS resolved via Fake-IP (198.18.0.14)'
          : 'Proxy core stopped; DNS hijack inactive',
        ...(running ? { detail: 'www.gstatic.com -> 198.18.0.14', latencyMs: 14 } : {}),
      },
      {
        id: 'google_204',
        status: running ? 'ok' : 'fail',
        summary: running ? 'HTTP 204 via proxy' : 'Proxy core is not running',
        ...(running ? { latencyMs: 118 } : {}),
      },
      {
        id: 'fcm_5228',
        status: running ? 'ok' : 'warn',
        summary: running
          ? 'FCM push channel (mtalk.google.com:5228) reachable via proxy'
          : 'Proxy core stopped; skipped FCM probe',
        ...(running ? { latencyMs: 132 } : {}),
      },
    ],
    ...(running
      ? {
          coreLogTail: [
            `time="2026-01-01T00:00:01Z" level=info msg="Mixed(http+socks) proxy listening at: 127.0.0.1:${mixedPort}"`,
            'time="2026-01-01T00:00:02Z" level=info msg="DNS server listening at: 127.0.0.1:1053"',
          ],
        }
      : {}),
  };
}

export function buildMockConnectivityTest(running: boolean): ConnectivityTestResponse {
  return {
    checkedAtMs: Date.now(),
    proxyRunning: running,
    sites: [
      {
        id: 'baidu',
        name: 'Baidu',
        category: 'domestic',
        status: 'ok',
        latencyMs: 26,
        httpStatus: 200,
      },
      {
        id: 'google',
        name: 'Google',
        category: 'global',
        status: running ? 'ok' : 'failed',
        ...(running
          ? { latencyMs: 124, httpStatus: 204 }
          : { detail: 'Proxy core is not running' }),
      },
      {
        id: 'github',
        name: 'GitHub',
        category: 'global',
        status: running ? 'ok' : 'failed',
        ...(running ? { latencyMs: 158, httpStatus: 200 } : { detail: 'Connection timed out' }),
      },
      {
        id: 'youtube',
        name: 'YouTube',
        category: 'streaming',
        status: running ? 'ok' : 'failed',
        ...(running ? { latencyMs: 141, httpStatus: 204 } : { detail: 'Connection timed out' }),
      },
      {
        id: 'openai',
        name: 'ChatGPT',
        category: 'ai',
        status: running ? 'ok' : 'failed',
        ...(running
          ? { latencyMs: 176, httpStatus: 200 }
          : { detail: 'Proxy core is not running' }),
      },
      {
        id: 'claude',
        name: 'Claude',
        category: 'ai',
        status: running ? 'restricted' : 'failed',
        ...(running
          ? { latencyMs: 189, httpStatus: 403, detail: 'Region or ASN restricted' }
          : { detail: 'Proxy core is not running' }),
      },
      {
        id: 'netflix',
        name: 'Netflix',
        category: 'streaming',
        status: running ? 'ok' : 'failed',
        ...(running ? { latencyMs: 162, httpStatus: 200 } : { detail: 'Connection timed out' }),
      },
      {
        id: 'fcm',
        name: 'FCM',
        category: 'push',
        status: running ? 'ok' : 'failed',
        ...(running ? { latencyMs: 118 } : { detail: 'Proxy core is not running' }),
      },
    ],
  };
}

export function buildMockEgressIp(running: boolean): EgressIpResponse {
  return {
    checkedAtMs: Date.now(),
    proxy: running
      ? {
          ok: true,
          ip: '198.51.100.1',
          country: 'JP',
          region: 'Tokyo',
          city: 'Tokyo',
          isp: 'Example Transit JP',
          asn: 'AS64512',
          latencyMs: 116,
          source: 'ipinfo.example.invalid',
        }
      : {
          ok: false,
          error: 'Proxy core is not running',
        },
    direct: {
      ok: true,
      ip: '203.0.113.1',
      country: 'CN',
      region: 'Shanghai',
      city: 'Shanghai',
      isp: 'Example ISP CN',
      asn: 'AS64513',
      latencyMs: 38,
      source: 'ipip.example.invalid',
    },
  };
}
