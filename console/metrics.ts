type Node = { name: string; tailnet_ip: string };
type Path = {
  from: string;
  to: string;
  at: number;
  latency_ms?: number;
  transport?: 'direct' | 'peer_relay' | 'relay';
  online?: boolean;
  loss_pct?: number;
};
type Sample = { metric: Record<string, string>; value: [number, string] };

// One instant vector, no user-supplied PromQL or placeholder series.
const query = '{__name__=~"tailscale_(self_info|collector_last_success_timestamp_seconds|peer_(latency_ms|path|online|loss_pct))"}';

function transport(path: string): Path['transport'] {
  if (/^(直连|direct)$/i.test(path)) return 'direct';
  if (/^peer[_-]?relay(:|$)/i.test(path)) return 'peer_relay';
  if (/^(derp|relay)(:|$)/i.test(path)) return 'relay';
}

function observations(samples: Sample[], nodes: Node[]): Path[] {
  const names = new Set(nodes.map(n => n.name));
  const byIP = new Map(nodes.map(n => [n.tailnet_ip, n.name]));
  const resolve = (ip: string | undefined, name: string) =>
    ip ? byIP.get(ip) : names.has(name) ? name : undefined;
  const self = new Map<string, string>();
  const peers = new Map<string, string>();
  const published = new Map<string, { at: number; name: string }>();

  // A remote collector's instance can be a Pod address, not the source node.
  for (const { metric: m, value } of samples) {
    if (!m.instance) continue;
    if (m.__name__ === 'tailscale_self_info' && m.ip) self.set(m.instance, m.ip);
    if (m.__name__ === 'tailscale_peer_online' && m.peer_name && m.ip) {
      peers.set(`${m.instance}/${m.peer_name}`, m.ip);
    }
    if (m.__name__ === 'tailscale_collector_last_success_timestamp_seconds') {
      const at = Number(value[1]);
      if (Number.isFinite(at) && at > 0) published.set(m.instance, { at, name: m.node_name });
    }
  }

  const result = new Map<string, Path>();
  for (const { metric: m, value } of samples) {
    const source = published.get(m.instance);
    if (!source || !m.__name__.startsWith('tailscale_peer_')) continue;
    const from = resolve(self.get(m.instance), m.source_name || source.name);
    const to = resolve(m.ip || peers.get(`${m.instance}/${m.peer_name}`), m.peer_name);
    if (!from || !to || from === to) continue;

    const v = Number(value[1]);
    if (!Number.isFinite(v) || v < 0 || !value[1].trim()) continue;
    const key = `${from}/${to}`;
    const prior = result.get(key);
    if (prior && prior.at > source.at) continue;
    const row: Path = prior?.at === source.at ? prior : { from, to, at: source.at };
    if (m.__name__ === 'tailscale_peer_latency_ms') row.latency_ms = v;
    else if (m.__name__ === 'tailscale_peer_loss_pct' && v <= 100) row.loss_pct = v;
    else if (m.__name__ === 'tailscale_peer_online' && (v === 0 || v === 1)) row.online = v === 1;
    else if (m.__name__ === 'tailscale_peer_path' && v === 1) {
      const kind = transport(m.path);
      if (!kind) continue;
      row.transport = kind;
    } else continue;
    result.set(key, row);
  }
  return [...result.values()];
}

export async function paths(base: string, nodes: Node[]): Promise<Path[]> {
  const url = new URL(base);
  url.pathname = url.pathname.replace(/\/+$/, '') + '/api/v1/query';
  url.search = new URLSearchParams({ query, timeout: '3s' }).toString();
  const response = await fetch(url, { signal: AbortSignal.timeout(4000), redirect: 'error' });
  if (!response.ok) throw new Error(`Prometheus HTTP ${response.status}`);
  const body = await response.json();
  if (body.status !== 'success' || body.data?.resultType !== 'vector') {
    throw new Error('Expected a Prometheus instant vector');
  }
  return observations(body.data.result, nodes);
}
