import {test} from 'node:test';
import assert from 'node:assert/strict';
import {generateKeyPairSync, sign} from 'node:crypto';
import {Fleet} from './fleet.ts';
import {readInventory} from './inventory.ts';

const node={name:'east',tailnet_ip:'100.64.0.1',pod_cidr:'10.32.1.0/24'};
const view={cluster:'demo',issued_at:10,expires_at:30,topology:{schema:1,nodes:[node]}};
const entry={
  node:'east',mode:'apply',version:'1.0.1',snapshot_at:10,
  plan:{report:{node:'east',peers:0,findings:[]}, transaction:null},
};

test('authenticate exact publication bytes, audience and time',()=>{
  const {privateKey,publicKey}=generateKeyPairSync('ed25519');
  const bytes=Buffer.from(JSON.stringify(view));
  const signed=sign(null,Buffer.concat([Buffer.from('hybridscale/publication/v1\0'),bytes]),privateKey);
  const encoded=JSON.stringify({payload:bytes.toString('base64'),signature:signed.toString('base64')});
  assert.deepEqual(readInventory(encoded,publicKey,'demo',10),view);
  assert.throws(()=>readInventory(encoded,publicKey,'demo',30));
  assert.throws(()=>readInventory(encoded,publicKey,'other',20));
  assert.throws(()=>readInventory(encoded,generateKeyPairSync('ed25519').publicKey,'demo',10));
});

test('bind the TLS identity to both report and plan; discard reassigned reports',()=>{
  const fleet=new Fleet();
  assert.equal(fleet.accept('east',entry,11),503);
  fleet.update(view);
  assert.equal(fleet.accept('west',entry,12),403);
  assert.equal(fleet.accept('east',{...entry,plan:{...entry.plan,report:{...entry.plan.report,node:'west'}}},12),400);
  assert.equal(fleet.accept('east',entry,12),204);
  assert.equal(fleet.status()?.nodes[0].report?.received_at,12);
  assert.equal(fleet.status()?.nodes[0].report?.last_apply_ok,undefined);
  assert.equal(fleet.accept('east',entry,30),503);
  fleet.update({...view,issued_at:20,topology:{schema:1,nodes:[{...node,tailnet_ip:'100.64.0.2'}]}});
  fleet.update(view);
  assert.equal(fleet.status()?.issued_at,20);
  assert.equal(fleet.status()?.nodes[0].report,undefined);
});
