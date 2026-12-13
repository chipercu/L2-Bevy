import test from 'node:test';
import assert from 'node:assert/strict';
import {AssetCache} from '../web/asset-cache.mjs';
import {encodePack} from '../web/l2pack.mjs';
import {PackReader} from '../web/l2pack-fetch.mjs';
import {sha256,validateManifest} from '../web/asset-manifest.mjs';
function memoryDirectory(){
 const files=new Map();
 return {files,async getFileHandle(name,{create=false}={}){
  if(!files.has(name)){if(!create)throw Object.assign(Error('Missing'),{name:'NotFoundError'});files.set(name,new Uint8Array());}
  return {async getFile(){const b=files.get(name);return {size:b.length,arrayBuffer:async()=>b.slice().buffer};},
   async createWritable(){let b;return {async write(v){b=typeof v==='string'?new TextEncoder().encode(v):new Uint8Array(v instanceof ArrayBuffer?v:v.buffer.slice(v.byteOffset,v.byteOffset+v.byteLength)).slice();},async close(){files.set(name,b);},async abort(){}};}};
 },async getDirectoryHandle(){return this;}};
}
test('pack installation, warm cache, corruption fallback and lazy streaming',async()=>{
 const blobs=[Uint8Array.of(1,2),Uint8Array.of(3,4)];
 const assets=await Promise.all(blobs.map(async(b,i)=>({path:'asset'+i,bytes:b.length,sha256:await sha256(b)})));
 const contentVersion=await sha256(new TextEncoder().encode(JSON.stringify(assets)));
 const snapshot=await validateManifest({schema:1,assets,contentVersion});
 const bytes=await encodePack(blobs);
 const pack={sha256:await sha256(bytes),bytes:bytes.length,blobs:assets.map(a=>a.sha256).sort()};
 const index={packs:[pack]};
 let requests=[],corrupt=false;
 const fetcher=async url=>{
  requests.push(url);
  if(url.includes('/packs/'))return new Response(corrupt?new Uint8Array(bytes.length):bytes);
  const i=assets.findIndex(a=>url.endsWith(a.sha256));
  return new Response(blobs[i]);
 };
 function cache(directory){const c=new AssetCache(snapshot,directory,fetcher);c.packReader=new PackReader(index,fetcher);return c;}
 const directory=memoryDirectory(),cold=cache(directory);
 for(const a of assets)await cold.installOne(a.path);
 await cold.finishInstallation();
 assert.equal(requests.length,1);assert.match(requests[0],/packs/);
 assert.equal(cold.stats.packRequests,1);
 for(const a of assets)assert.equal(await sha256(directory.files.get(a.sha256)),a.sha256);
 requests=[];const warm=cache(directory);
 for(const a of assets)await warm.installOne(a.path);
 assert.equal(requests.length,0);
 requests=[];corrupt=true;const fallback=cache(memoryDirectory());
 for(const a of assets)await fallback.installOne(a.path);
 assert.equal(requests.filter(u=>u.includes('/packs/')).length,1);
 assert.equal(requests.filter(u=>u.includes('/blobs/')).length,2);
 assert.equal(fallback.stats.packFallbacks,1);
 requests=[];const lazy=cache(memoryDirectory());
 await lazy.read(assets[0].path);
 assert.equal(requests.length,1);assert.match(requests[0],/blobs/);
});

test('partial release update reuses unchanged packs and preserves old snapshot',async()=>{
 const directory=memoryDirectory(),payloads=new Map(),requests=[];
 async function release(values){
  const blobs=values.map(v=>Uint8Array.of(v));
  const assets=await Promise.all(blobs.map(async(b,i)=>({path:'asset'+i,bytes:b.length,sha256:await sha256(b)})));
  const contentVersion=await sha256(new TextEncoder().encode(JSON.stringify(assets)));
  const snapshot=await validateManifest({schema:1,assets,contentVersion});
  const packs=[];
  for(let i=0;i<blobs.length;i+=2){
   const bytes=await encodePack(blobs.slice(i,i+2));
   const sha=await sha256(bytes);
   payloads.set(sha+'.l2pack',bytes);
   packs.push({sha256:sha,bytes:bytes.length,blobs:assets.slice(i,i+2).map(a=>a.sha256).sort()});
  }
  for(let i=0;i<assets.length;i++)payloads.set(assets[i].sha256,blobs[i]);
  const fetcher=async url=>{
   requests.push(url);
   const bytes=payloads.get(url.split('/').pop());
   return bytes?new Response(bytes):new Response(null,{status:404});
  };
  const cache=new AssetCache(snapshot,directory,fetcher);
  cache.packReader=new PackReader({packs},fetcher);
  return {cache,assets,packs};
 }
 async function install(r){
  for(const a of r.assets)await r.cache.installOne(a.path);
  await r.cache.finishInstallation();
 }
 const old=await release([1,2,3,4]);
 await install(old);
 assert.equal(requests.length,2);
 requests.length=0;
 const next=await release([1,2,3,5]);
 assert.equal(old.packs[0].sha256,next.packs[0].sha256);
 assert.notEqual(old.packs[1].sha256,next.packs[1].sha256);
 await install(next);
 assert.equal(requests.length,1);
 assert.ok(requests[0].endsWith(next.packs[1].sha256+'.l2pack'));
 assert.equal(next.cache.stats.networkBytes,next.packs[1].bytes);
 requests.length=0;
 assert.deepEqual(new Uint8Array(await old.cache.read('asset3')),Uint8Array.of(4));
 assert.deepEqual(new Uint8Array(await next.cache.read('asset3')),Uint8Array.of(5));
 assert.equal(requests.length,0);
 assert.ok(directory.files.has(old.assets[3].sha256));
});
