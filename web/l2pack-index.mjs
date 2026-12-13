import {MAX_PACK_BYTES,MAX_PACK_ENTRIES} from './l2pack.mjs';
const hex=/^[0-9a-f]{64}$/;
// Call only after verifying the enclosing signed release descriptor.
export function validatePackIndex(value,snapshot){
 if(!value||value.schema!==1||value.contentVersion!==snapshot.version||!Array.isArray(value.packs)||!Array.isArray(value.loose))throw Error('Invalid transport index');
 const sizes=new Map([...snapshot.index.values()].map(r=>[r.sha256,r.bytes]));
 const seen=new Set(),packIds=new Set(),packs=[],loose=[];
 const claim=d=>{
   if(typeof d!=='string'||!hex.test(d)||!sizes.has(d)||seen.has(d))throw Error('Invalid transport membership');
   seen.add(d);return sizes.get(d);
 };
 for(const p of value.packs){
   if(!p||typeof p.sha256!=='string'||!hex.test(p.sha256)||packIds.has(p.sha256)||!Array.isArray(p.blobs)||!p.blobs.length||p.blobs.length>MAX_PACK_ENTRIES||!Number.isSafeInteger(p.bytes)||p.bytes>MAX_PACK_BYTES)throw Error('Invalid pack record');
   packIds.add(p.sha256);
   let size=16,previous='';
   const blobs=[];
   for(const d of p.blobs){
     size+=48+claim(d);
     if(d<=previous||size>MAX_PACK_BYTES)throw Error('Invalid pack order or size');
     previous=d;blobs.push(d);
   }
   if(size!==p.bytes)throw Error('Pack size mismatch');
   packs.push(Object.freeze({sha256:p.sha256,bytes:p.bytes,blobs:Object.freeze(blobs)}));
 }
 for(const d of value.loose){claim(d);loose.push(d);}
 if(seen.size!==sizes.size)throw Error('Incomplete transport coverage');
 return Object.freeze({schema:1,contentVersion:snapshot.version,packs:Object.freeze(packs),loose:Object.freeze(loose)});
}
