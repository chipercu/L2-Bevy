import test from 'node:test';
import assert from 'node:assert/strict';
import {encodePack} from '../web/l2pack.mjs';
import {sha256} from '../web/asset-manifest.mjs';
import {PackReader} from '../web/l2pack-fetch.mjs';
test('coalesced bounded pack fetch and corruption rejection',async()=>{
 const a=Uint8Array.of(1),b=Uint8Array.of(2),bytes=await encodePack([a,b]);
 const blobs=[await sha256(a),await sha256(b)].sort();
 const pack={sha256:await sha256(bytes),bytes:bytes.length,blobs};
 let calls=0;
 const reader=new PackReader({packs:[pack]},async()=>{calls++;return new Response(bytes);});
 const result=await Promise.all(blobs.map(d=>reader.read(d)));
 assert.equal(calls,1);
 for(let i=0;i<blobs.length;i++)assert.equal(await sha256(result[i]),blobs[i]);
 assert.equal(await reader.read('unknown'),null);
 for(const body of [bytes.slice(0,-1),new Uint8Array(bytes.length+1),new Uint8Array(bytes.length)]){
  const bad=new PackReader({packs:[pack]},async()=>new Response(body));
  await assert.rejects(bad.read(blobs[0]));
 }
});
