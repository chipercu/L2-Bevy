import test from 'node:test';
import assert from 'node:assert/strict';
import {sha256, validateManifest} from '../web/asset-manifest.mjs';
import {AssetCache} from '../web/asset-cache.mjs';
const bytes = new TextEncoder().encode('hello');
const record = {path:'world/test.bin',bytes:5,sha256:await sha256(bytes)};
const manifest = async assets => ({schema:1,assets,contentVersion:await sha256(new TextEncoder().encode(JSON.stringify(assets)))});
test('manifest rejects duplicates, traversal and wrong version',async()=>{
  await validateManifest(await manifest([record]));
  await assert.rejects(validateManifest(await manifest([record,record])));
  await assert.rejects(validateManifest(await manifest([{...record,path:'../test'}])));
  await assert.rejects(validateManifest({...await manifest([record]),contentVersion:'0'.repeat(64)}));
});
test('HTTP fallback deduplicates requests and rejects corrupt data',async()=>{
  const snapshot = await validateManifest(await manifest([record]));
  let calls=0;
  const cache=new AssetCache(snapshot,null,async()=>{calls++;return new Response(bytes);});
  const [a,b]=await Promise.all([cache.read(record.path),cache.read(record.path)]);
  assert.equal(calls,1);
  assert.notEqual(a,b);
  assert.deepEqual(new Uint8Array(a),bytes);
  const bad=new AssetCache(snapshot,null,async()=>new Response('wrong'));
  await assert.rejects(bad.read(record.path),/integrity/);
});
