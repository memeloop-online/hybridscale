import {readFileSync, readdirSync} from 'node:fs';
import {createServer as http} from 'node:http';
import {createServer as https} from 'node:https';
import {createPublicKey} from 'node:crypto';
import {setTimeout as sleep} from 'node:timers/promises';
import {Fleet} from './fleet.ts';
import {download, readInventory} from './inventory.ts';
import {paths} from './metrics.ts';

const fleet = new Fleet();
const seconds = () => Math.floor(Date.now()/1000);
const pem = (file: string) => readFileSync(`/client/${file}`);
const tls = {ca:pem('ca.pem'), key:pem('client.key'), cert:pem('client.pem')};
const key = createPublicKey(pem('public.pem'));
const cluster = process.env.HYBRIDSCALE_CLUSTER;
const url = new URL(process.env.HYBRIDSCALE_BUNDLE!);
if (!cluster || url.protocol !== 'https:') throw Error('Set HYBRIDSCALE_CLUSTER and HTTPS HYBRIDSCALE_BUNDLE');

async function refresh() {
  for (;;) {
    try {
      fleet.update(readInventory(await download(url,tls), key, cluster!, seconds()));
    } catch {
      console.warn('Topology refresh failed; retaining the last verified snapshot');
    }
    await sleep(fleet.status() ? 30000 : 5000);
  }
}
void refresh();

// Only enrolled machine identities may post. There is no browser API on this port.
https({
  key:readFileSync('/tls/tls.key'), cert:readFileSync('/tls/tls.crt'), ca:tls.ca,
  requestCert:true, rejectUnauthorized:true, requestTimeout:15000,
}, async (req,res) => {
  if (req.method !== 'POST' || req.url !== '/report') return res.writeHead(404).end();
  const identity = req.socket.getPeerCertificate().subject?.CN;
  if (!identity || Array.isArray(identity)) return res.writeHead(403).end();
  try {
    let size=0;
    const parts: Buffer[]=[];
    for await (const chunk of req) {
      size+=chunk.length;
      if (size>1024*1024) return res.writeHead(413).end();
      parts.push(chunk);
    }
    const report = JSON.parse(Buffer.concat(parts).toString('utf8'));
    res.writeHead(fleet.accept(identity,report,seconds())).end();
  } catch {
    res.writeHead(400).end();
  }
}).listen(8443);

const mime = new Map([['html','text/html'],['css','text/css'],['js','text/javascript'],['svg','image/svg+xml']]);
const assets = new Map<string,{type:string,body:Buffer}>();
const root = new URL('./public/',import.meta.url);
for (const file of readdirSync(root)) {
  const type = mime.get(file.split('.').pop()!);
  if (type) assets.set('/'+file, {type, body:readFileSync(new URL(file,root))});
}
const version = readFileSync(new URL('./VERSION',import.meta.url),'utf8').trim();
const prometheus = process.env.HYBRIDSCALE_PROMETHEUS;

// The OIDC reverse proxy shares this network namespace. Never expose this listener.
http(async (req,res)=>{
  res.setHeader('Cache-Control','no-store');
  res.setHeader('X-Content-Type-Options','nosniff');
  res.setHeader('Content-Security-Policy',"default-src 'self'; frame-ancestors 'none'; object-src 'none'; base-uri 'none'");
  if (req.method!=='GET') return res.writeHead(405).end();
  const path=req.url!.split('?')[0];
  if (path==='/api/status') {
    const view=fleet.status();
    if (!view) return res.writeHead(503).end();
    const links = prometheus ? await paths(prometheus,view.nodes).catch(()=>[]) : [];
    return res.writeHead(200,{'Content-Type':'application/json'}).end(
      JSON.stringify({...view,version,paths:links}));
  }
  const asset=assets.get(path==='/'?'/index.html':path);
  if (!asset) return res.writeHead(404).end();
  res.writeHead(200,{'Content-Type':asset.type+'; charset=utf-8'}).end(asset.body);
}).listen(8080,'127.0.0.1');
