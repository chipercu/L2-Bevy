import fs from 'node:fs/promises';
import path from 'node:path';
import {fileURLToPath} from 'node:url';
import {validateManifest} from '../web/asset-manifest.mjs';
export async function benchmark(manifest,transport){
 const {index,packages}=await validateManifest(manifest);
 if(transport.schema!==1||transport.contentVersion!==manifest.contentVersion)throw Error('Transport version mismatch');
 const sizes=new Map([...index.values()].map(r=>[r.sha256,r.bytes]));
 const mapping=new Map();
 for(const pack of transport.packs){
   let size=16;
   for(const digest of pack.blobs){
     if(!sizes.has(digest)||mapping.has(digest))throw Error('Invalid pack membership');
     mapping.set(digest,pack);size+=48+sizes.get(digest);
   }
   if(size!==pack.bytes)throw Error('Pack size mismatch');
 }
 for(const digest of transport.loose){
   if(!sizes.has(digest)||mapping.has(digest))throw Error('Invalid loose membership');
   mapping.set(digest,null);
 }
 if(mapping.size!==sizes.size)throw Error('Incomplete transport');
 const all=[...sizes.keys()].sort();
 const required=packages? [...new Set(packages.filter(p=>p.required).flatMap(p=>p.paths.map(n=>index.get(n).sha256)))].sort():all;
 function scenario(name,wanted,cached){
   const missing=wanted.filter(d=>!cached.has(d)),selected=new Set();
   let blobBytes=0,packBytes=0,packRequests=0;
   for(const d of missing){
     blobBytes+=sizes.get(d);
     const pack=mapping.get(d);
     if(!pack){packBytes+=sizes.get(d);packRequests++;}
     else if(!selected.has(pack)){selected.add(pack);packBytes+=pack.bytes;packRequests++;}
   }
   return {name,missing:missing.length,blobRequests:missing.length,blobBytes,packRequests,packBytes,extraBytes:packBytes-blobBytes};
 }
 return {schema:1,contentVersion:manifest.contentVersion,model:'whole-pack fetch, no eviction, no retries, per-scenario deduplication',scenarios:[
 scenario('cold-full',all,new Set()),
 scenario('cold-launcher',required,new Set()),
 scenario('warm-full',all,new Set(all)),
 scenario('half-cached',all,new Set(all.filter((_,i)=>i%2===0))),
 scenario('sparse-streaming',all.filter((_,i)=>i%10===0),new Set())
 ]};
}
if(process.argv[1]&&path.resolve(process.argv[1])===fileURLToPath(import.meta.url)){
 if(process.argv.length!==4)throw Error('Usage: node scripts/benchmark-l2pack.mjs manifest.json transport.experimental.json');
 const [manifest,transport]=await Promise.all(process.argv.slice(2).map(async p=>JSON.parse(await fs.readFile(p,'utf8'))));
 console.log(JSON.stringify(await benchmark(manifest,transport),null,2));
}
