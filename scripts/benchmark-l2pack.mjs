import fs from 'node:fs/promises';
import path from 'node:path';
import {fileURLToPath} from 'node:url';
import {validateManifest} from '../web/asset-manifest.mjs';
import {validatePackIndex} from '../web/l2pack-index.mjs';
export async function benchmark(manifest,transport,previousManifest=null){
 const snapshot=await validateManifest(manifest);
 const {index,packages}=snapshot;
 transport=validatePackIndex(transport,snapshot);
 const sizes=new Map([...index.values()].map(r=>[r.sha256,r.bytes]));
 const mapping=new Map();
 for(const pack of transport.packs)for(const digest of pack.blobs)mapping.set(digest,pack);
 for(const digest of transport.loose)mapping.set(digest,null);
 const all=[...sizes.keys()].sort();
 const required=packages? [...new Set(packages.filter(p=>p.required).flatMap(p=>p.paths.map(n=>index.get(n).sha256)))].sort():[...new Set([...index.values()].filter(r=>!(r.path.startsWith('world/prepared-v1/') || r.path.includes('/terrain/chunks/'))).map(r=>r.sha256))].sort();
 const requiredSet=new Set(required);
 function scenario(name,wanted,cached,install=false){
   const missing=wanted.filter(d=>!cached.has(d)),selected=new Set();
   let blobBytes=0,packBytes=0,packRequests=0,clientBytes=0,clientRequests=0;
   const clientSelected=new Set();
   for(const d of missing){
     blobBytes+=sizes.get(d);
     const pack=mapping.get(d);
     if(install&&pack&&pack.blobs.every(x=>requiredSet.has(x))){
       if(!clientSelected.has(pack)){clientSelected.add(pack);clientBytes+=pack.bytes;clientRequests++;}
     }else{clientBytes+=sizes.get(d);clientRequests++;}
     if(!pack){packBytes+=sizes.get(d);packRequests++;}
     else if(!selected.has(pack)){selected.add(pack);packBytes+=pack.bytes;packRequests++;}
   }
   return {name,missing:missing.length,blobRequests:missing.length,blobBytes,packRequests,packBytes,extraBytes:packBytes-blobBytes,clientRequests,clientBytes,clientExtraBytes:clientBytes-blobBytes};
 }
 const previous=previousManifest?await validateManifest(previousManifest):null;
 const previousRequired=previous?new Set(previous.packages
   ?previous.packages.filter(p=>p.required).flatMap(p=>p.paths.map(n=>previous.index.get(n).sha256))
   :[...previous.index.values()].filter(r=>!(r.path.startsWith('world/prepared-v1/') || r.path.includes('/terrain/chunks/'))).map(r=>r.sha256)):null;
 return {schema:1,contentVersion:manifest.contentVersion,model:'whole-pack fetch, no eviction, no retries, per-scenario deduplication; client fields model sequential OPFS installation of required-only packs, lazy reads use blobs',scenarios:[
 scenario('cold-full',all,new Set()),
 scenario('cold-launcher',required,new Set(),true),
 scenario('warm-full',all,new Set(all)),
 scenario('half-cached',all,new Set(all.filter((_,i)=>i%2===0))),
 scenario('sparse-streaming',all.filter((_,i)=>i%10===0),new Set()),
 scenario('partial-launcher',required,new Set(required.filter((_,i)=>i%2===0)),true),
 ...(previousRequired?[scenario('release-update-launcher',required,previousRequired,true)]:[])
 ]};
}
if(process.argv[1]&&path.resolve(process.argv[1])===fileURLToPath(import.meta.url)){
 if(![4,5].includes(process.argv.length))throw Error('Usage: node scripts/benchmark-l2pack.mjs manifest.json transport.experimental.json [previous-manifest.json]');
 const [manifest,transport,previousManifest]=await Promise.all(process.argv.slice(2).map(async p=>JSON.parse(await fs.readFile(p,'utf8'))));
 console.log(JSON.stringify(await benchmark(manifest,transport,previousManifest),null,2));
}
