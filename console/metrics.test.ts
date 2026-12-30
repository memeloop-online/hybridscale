import assert from 'node:assert/strict';
import { test, type TestContext } from 'node:test';
import { paths } from './metrics.ts';

const base = 'https://metrics.invalid/prefix/';
const nodes = [
  { name: 'alpha', tailnet_ip: '192.0.2.11' },
  { name: 'beta', tailnet_ip: '192.0.2.12' },
];
const [a, b] = nodes;
const sample = (name: string, value: number, labels: Record<string, string> = {}) => ({
  metric: { __name__: `tailscale_${name}`, instance: 'exporter:9100', ...labels },
  value: [1800000000, String(value)],
});
const stamp = sample('collector_last_success_timestamp_seconds', 1700000000, { node_name: a.name });
const peer = { peer_name: b.name };

function vector(t: TestContext, result: ReturnType<typeof sample>[]) {
  return t.mock.method(globalThis, 'fetch', async () =>
    Response.json({ status: 'success', data: { resultType: 'vector', result } }));
}

test('joins by collector and exact IP, not display names or scrape time', async t => {
  const alias = { source_name: b.name, peer_name: a.name };
  const request = vector(t, [
    sample('peer_path', 1, { ...alias, path: 'PeerRelay:relay.invalid:1234' }),
    sample('peer_latency_ms', 12.5, { ...alias, ip: b.tailnet_ip }),
    sample('peer_loss_pct', 0, alias),
    sample('peer_online', 1, { peer_name: a.name, ip: b.tailnet_ip }),
    sample('self_info', 1, { ip: a.tailnet_ip }),
    stamp,
  ]);
  const rows = await paths(`${base}?query=ignored`, [...nodes, { name: 'untrusted', tailnet_ip: '192.0.2.13' }]);
  assert.deepEqual(rows, [{
    from: 'alpha', to: 'beta', at: 1700000000,
    latency_ms: 12.5, transport: 'peer_relay', online: true, loss_pct: 0,
  }]);
  assert.equal(request.mock.callCount(), 1);
  const [url, options] = request.mock.calls[0].arguments;
  assert.equal(String(url).split('?')[0], `${base}api/v1/query`);
  assert.doesNotMatch(decodeURIComponent(String(url)), /ignored|untrusted/);
  assert.equal(options?.redirect, 'error');
  assert.ok(options?.signal instanceof AbortSignal);
});

test('preserves direction; neither online nor absent RTT implies a loss rate', async t => {
  const reverse = { instance: 'other', source_name: b.name, peer_name: a.name };
  vector(t, [
    stamp,
    sample('peer_online', 1, peer),
    sample('peer_path', 1, { ...peer, path: '未知' }),
    sample('peer_latency_ms_placeholder', -1, peer),
    sample('peer_latency_ms', NaN, peer),
    sample('peer_loss_pct', 101, peer),
    sample('collector_last_success_timestamp_seconds', 1700000002, { instance: 'other', node_name: b.name }),
    sample('peer_online', 0, reverse),
    sample('peer_loss_pct', 100, reverse),
  ]);
  assert.deepEqual(await paths(base, nodes), [
    { from: 'alpha', to: 'beta', at: 1700000000, online: true },
    { from: 'beta', to: 'alpha', at: 1700000002, online: false, loss_pct: 100 },
  ]);
});

test('ignores self, non-members, and collectors without a publication time', async t => {
  vector(t, [
    stamp,
    sample('peer_latency_ms', 0, { peer_name: a.name }),
    sample('peer_latency_ms', 1, { ...peer, ip: '192.0.2.99' }),
    sample('peer_latency_ms', 2, { ...peer, source_name: a.name, instance: 'missing' }),
    sample('collector_last_success_timestamp_seconds', 0, { instance: 'new', node_name: a.name }),
    sample('peer_online', 1, { ...peer, instance: 'new' }),
  ]);
  assert.deepEqual(await paths(base, nodes), []);
});

test('does not carry measurements across collector replacements', async t => {
  const next = { ...peer, instance: 'replacement' };
  vector(t, [
    stamp,
    sample('collector_last_success_timestamp_seconds', 1700000010, { instance: 'replacement', node_name: a.name }),
    sample('peer_path', 1, { ...peer, path: 'DERP:example' }),
    sample('peer_path', 1, { ...next, path: '直连' }),
    sample('peer_latency_ms', 0, next),
    sample('peer_loss_pct', 5, peer),
  ]);
  assert.deepEqual(await paths(base, nodes), [
    { from: 'alpha', to: 'beta', at: 1700000010, latency_ms: 0, transport: 'direct' },
  ]);
});

test('propagates upstream failures without exposing the response body', async t => {
  t.mock.method(globalThis, 'fetch', async () => new Response('private details', { status: 503 }));
  await assert.rejects(paths(base, nodes), { message: 'Prometheus HTTP 503' });
});
