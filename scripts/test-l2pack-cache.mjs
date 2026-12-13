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
