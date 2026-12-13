import {sha256} from './asset-manifest.mjs';
export const MAX_PACK_BYTES=16*1024*1024;
export const MAX_PACK_ENTRIES=4096;
const HEADER=16, RECORD=48;
const hex=b=>Array.from(b,x=>x.toString(16).padStart(2,'0')).join('');
export async function encodePack(blobs){
  if(!Array.isArray(blobs)||blobs.length>MAX_PACK_ENTRIES)throw Error('Pack count');
  let total=HEADER+RECORD*blobs.length;
  const entries=[];
  for(const blob of blobs){
    if(!(blob instanceof Uint8Array))throw Error('Pack input');
    total+=blob.byteLength;
    if(total>MAX_PACK_BYTES)throw Error('Pack size');
    const bytes=Uint8Array.from(blob);
    entries.push({digest:await sha256(bytes),bytes});
  }
  entries.sort((a,b)=>a.digest<b.digest?-1:a.digest>b.digest?1:0);
  const out=new Uint8Array(total),view=new DataView(out.buffer);
  out.set([76,50,80,75]);view.setUint32(4,1,true);view.setUint32(8,entries.length,true);
  let offset=HEADER+RECORD*entries.length;
  for(let i=0;i<entries.length;i++){
    const {digest,bytes}=entries[i],at=HEADER+i*RECORD;
    if(i&&digest===entries[i-1].digest)throw Error('Duplicate digest');
    for(let j=0;j<32;j++)out[at+j]=parseInt(digest.slice(j*2,j*2+2),16);
    view.setBigUint64(at+32,BigInt(offset),true);
    view.setBigUint64(at+40,BigInt(bytes.length),true);
    out.set(bytes,offset);offset+=bytes.length;
  }
  return out;
}
export async function decodePack(input,expectedDigest){
  if(!(input instanceof Uint8Array)||input.length<HEADER||input.length>MAX_PACK_BYTES)throw Error('Pack size');
  const bytes=Uint8Array.from(input),view=new DataView(bytes.buffer);
  if(hex(bytes.subarray(0,4))!=='4c32504b'||view.getUint32(4,true)!==1||view.getUint32(12,true)!==0)throw Error('Pack header');
  const count=view.getUint32(8,true);
  if(count>MAX_PACK_ENTRIES||HEADER+RECORD*count>bytes.length)throw Error('Pack count');
  if(expectedDigest!==undefined&&await sha256(bytes)!==expectedDigest)throw Error('Pack digest');
  let offset=HEADER+RECORD*count,previous='';
  const result=new Map();
  for(let i=0;i<count;i++){
    const at=HEADER+i*RECORD,digest=hex(bytes.subarray(at,at+32));
    const start=view.getBigUint64(at+32,true),length=view.getBigUint64(at+40,true);
    if(digest<=previous||start!==BigInt(offset)||length>BigInt(bytes.length-offset))throw Error('Pack index');
    const end=offset+Number(length),blob=bytes.slice(offset,end);
    if(await sha256(blob)!==digest)throw Error('Blob digest');
    result.set(digest,blob);previous=digest;offset=end;
  }
  if(offset!==bytes.length)throw Error('Pack trailing bytes');
  return result;
}
