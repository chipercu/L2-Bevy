import fs from 'node:fs/promises';
import path from 'node:path';
import {validateManifest,verifyBytes,sha256} from '../web/asset-manifest.mjs';
import {encodePack,MAX_PACK_BYTES,MAX_PACK_ENTRIES} from '../web/l2pack.mjs';
import {fileURLToPath} from 'node:url';
export async function compilePacks(source,destination,{maxBytes=MAX_PACK_BYTES,smallBytes=256*1024,manifest:providedManifest}={}){
 if(!Number.isSafeInteger(maxBytes)||maxBytes<64||maxBytes>MAX_PACK_BYTES||!Number.isSafeInteger(smallBytes)||smallBytes<0)throw Error('Invalid pack limits');
 const root=await fs.realpath(source);
 const manifest=providedManifest??JSON.parse(await fs.readFile(path.join(root,'manifest.json'),'utf8'));
 const {index,packages}=await validateManifest(manifest);
 const parent=await fs.realpath(path.dirname(path.resolve(destination)));
 const out=path.join(parent,path.basename(destination));
 const relative=path.relative(root,out);
 if(!relative||(!relative.startsWith('..'+path.sep)&&relative!=='..'&&!path.isAbsolute(relative)))throw Error('Output must be outside source');
 await fs.mkdir(out);
 const seen=new Set(),packs=[],loose=[];
 let group=[];
 async function flush(){
   if(!group.length)return;
   const bytes=await encodePack(group.map(x=>x.bytes));
   const digest=await sha256(bytes);
   await fs.writeFile(path.join(out,digest+'.l2pack'),bytes,{flag:'wx'});
   packs.push({sha256:digest,bytes:bytes.length,blobs:group.map(x=>x.digest).sort()});
   group=[];
 }
 // Match AssetCache.installationPlan, including legacy schema 1.
 // Required aliases must claim shared digests before optional packages.
 const groups=packages
   ? [...packages.filter(p=>p.required),...packages.filter(p=>!p.required)]
   : [{paths:[...index.keys()].filter(n=>!(n.startsWith('world/prepared-v1/') || n.includes('/terrain/chunks/')))},
      {paths:[...index.keys()].filter(n=>(n.startsWith('world/prepared-v1/') || n.includes('/terrain/chunks/')))}];
 // Split oversized groups by digest prefix, not by sequential path position.
 // Unchanged sibling buckets retain their content-addressed package identity.
 async function emitBucket(records,depth=0){
   if(!records.length)return;
   const total=16+records.reduce((n,r)=>n+48+r.bytes,0);
   if(total>maxBytes||records.length>MAX_PACK_ENTRIES){
     if(depth>=64)throw Error('Cannot split pack bucket');
     const buckets=new Map();
     for(const record of records){
       const key=record.sha256[depth];
       if(!buckets.has(key))buckets.set(key,[]);
       buckets.get(key).push(record);
     }
     for(const key of [...buckets.keys()].sort())await emitBucket(buckets.get(key),depth+1);
     return;
   }
   for(const record of records){
     const digest=record.sha256;
     const file=path.join(root,'blobs',digest.slice(0,2),digest);
     if(await fs.realpath(file)!==file)throw Error('Unexpected blob link');
     if((await fs.stat(file)).size!==record.bytes)throw Error('Blob size mismatch');
     const bytes=await fs.readFile(file);
     await verifyBytes(record,bytes);
     group.push({digest,bytes});
   }
   await flush();
 }
 for(const pkg of groups){
   const records=[];
   for(const name of [...pkg.paths].sort()){
     const record=index.get(name),digest=record.sha256;
     if(seen.has(digest))continue;
     seen.add(digest);
     if(record.bytes>smallBytes||record.bytes+64>maxBytes){loose.push(digest);continue;}
     records.push(record);
   }
   await emitBucket(records);
 }
 const report={schema:1,contentVersion:manifest.contentVersion,packs,loose:loose.sort(),metrics:{uniqueBlobs:seen.size,packedBlobs:seen.size-loose.length,requestsBefore:seen.size,requestsAfter:packs.length+loose.length,indexOverhead:packs.reduce((n,p)=>n+16+48*p.blobs.length,0),packBytes:packs.reduce((n,p)=>n+p.bytes,0)}};
 await fs.writeFile(path.join(out,'transport.experimental.json'),JSON.stringify(report,null,2)+'\n',{flag:'wx'});
 return report;
}
if(process.argv[1]&&path.resolve(process.argv[1])===fileURLToPath(import.meta.url)){
 if(process.argv.length!==4)throw Error('Usage: node scripts/compile-l2pack.mjs <distribution> <new-output-dir>');
 console.log((await compilePacks(process.argv[2],process.argv[3])).metrics);
}
