import { verify, type KeyObject } from 'node:crypto';
import { get } from 'node:https';

export type Peer = {name: string, tailnet_ip: string, pod_cidr: string};
export type Inventory = {
  cluster: string, issued_at: number, expires_at: number,
  topology: {schema: number, nodes: Peer[]}
};

export function readInventory(body: string, key: KeyObject, cluster: string, now: number): Inventory {
  const bundle = JSON.parse(body);
  const bytes = Buffer.from(bundle.payload, 'base64');
  const message = Buffer.concat([Buffer.from('hybridscale/publication/v1\0'), bytes]);
  if (!verify(null, message, key, Buffer.from(bundle.signature, 'base64'))) {
    throw Error('Invalid signature');
  }
  const view: Inventory = JSON.parse(bytes.toString('utf8'));
  if (view.cluster !== cluster || view.topology.schema !== 1 ||
      !(view.issued_at <= now && now < view.expires_at)) {
    throw Error('Wrong cluster, schema or validity window');
  }
  return view;
}

export function download(url: URL, tls: {cert: Buffer, key: Buffer, ca: Buffer}): Promise<string> {
  return new Promise((resolve, reject) => {
    get(url, {...tls, signal: AbortSignal.timeout(15000)}, res => {
      res.on('error', reject);
      if (res.statusCode !== 200) {
        res.resume();
        reject(Error('Topology unavailable'));
        return;
      }
      let body = '';
      res.setEncoding('utf8');
      res.on('data', part => { body += part; });
      res.on('end', () => resolve(body));
    }).on('error', reject);
  });
}
