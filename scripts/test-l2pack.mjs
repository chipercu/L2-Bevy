import {readFile} from 'node:fs/promises';
import test from 'node:test';
import assert from 'node:assert/strict';
import {encodePack,decodePack,MAX_PACK_BYTES,MAX_PACK_ENTRIES} from '../web/l2pack.mjs';
import {sha256} from '../web/asset-manifest.mjs';
test('deterministic roundtrip including empty blob',async()=>{
 const blobs=[Uint8Array.of(1,2),new Uint8Array(),Uint8Array.of(3)];
 const pack=await encodePack(blobs);
 assert.deepEqual(pack,await encodePack([...blobs].reverse()));
 const decoded=await decodePack(pack,await sha256(pack));
 for(const b of blobs)assert.deepEqual(decoded.get(await sha256(b)),b);
 assert.equal((await decodePack(await encodePack([]))).size,0);
 await assert.rejects(encodePack([blobs[0],blobs[0]]),/Duplicate/);
});
test('reject malformed packs',async()=>{
 const pack=await encodePack([Uint8Array.of(1,2),Uint8Array.of(3)]);
 for(const pos of [0,4,8,12,16,48,56,pack.length-1]){
   const bad=pack.slice();bad[pos]^=255;
   await assert.rejects(decodePack(bad));
 }
 await assert.rejects(decodePack(pack.slice(0,-1)));
 const trailing=new Uint8Array(pack.length+1);trailing.set(pack);
 await assert.rejects(decodePack(trailing),/trailing/);
 await assert.rejects(decodePack(pack,'0'.repeat(64)),/Pack digest/);
 await assert.rejects(encodePack([new Uint8Array(MAX_PACK_BYTES)]),/size/);
 await assert.rejects(encodePack(Array(MAX_PACK_ENTRIES+1).fill(new Uint8Array())),/count/);
 const bad=pack.slice();new DataView(bad.buffer).setBigUint64(56,2n**63n,true);
 await assert.rejects(decodePack(bad),/index/);
});

test('browser decoder reads the pack verified by the Rust compiler test',async()=>{
 const file=new URL('../crates/l2-build/tests/two-blobs.hex',import.meta.url);
 const bytes=Uint8Array.from(Buffer.from((await readFile(file,'utf8')).trim(),'hex'));
 const decoded=await decodePack(bytes,await sha256(bytes));
 assert.equal(decoded.size,2);
 for(const text of ['abc','def']){
  const original=new TextEncoder().encode(text);
  assert.deepEqual(decoded.get(await sha256(original)),original);
 }
});
