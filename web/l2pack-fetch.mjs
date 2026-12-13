import {decodePack,MAX_PACK_BYTES} from './l2pack.mjs';
// One in-flight package per reader. No persistent package buffers.
export class PackReader {
 constructor(index,fetcher=globalThis.fetch.bind(globalThis)){
  this.fetcher=fetcher;this.byBlob=new Map();this.active=null;
  for(const pack of index.packs)for(const digest of pack.blobs)this.byBlob.set(digest,pack);
 }
 async read(digest,onPack){
  const pack=this.byBlob.get(digest);
  if(!pack)return null;
  if(this.active&&this.active.pack!==pack)return null;
  if(!this.active){
   const job=this.download(pack).then(async decoded=>{if(onPack)await onPack(decoded,pack);return decoded;});
   this.active={pack,job};
   const clear=()=>{if(this.active?.job===job)this.active=null;};
   job.then(clear,clear);
  }
  const decoded=await this.active.job;
  return decoded.get(digest).buffer;
 }
 async download(pack){
  if(!Number.isSafeInteger(pack.bytes)||pack.bytes<16||pack.bytes>MAX_PACK_BYTES)throw Error('Pack size');
  const controller=new AbortController();
  const timer=setTimeout(()=>controller.abort(),45000);
  let reader;
  try{
   const response=await this.fetcher('/assets/distribution/packs/'+pack.sha256+'.l2pack',{signal:controller.signal,cache:'no-store'});
   if(!response.ok||!response.body)throw Error('Pack HTTP');
   reader=response.body.getReader();
   const bytes=new Uint8Array(pack.bytes);let offset=0;
   for(;;){
    const {done,value}=await reader.read();
    if(done)break;
    if(value.byteLength>bytes.length-offset)throw Error('Pack body exceeds signed size');
    bytes.set(value,offset);offset+=value.byteLength;
   }
   if(offset!==bytes.length)throw Error('Pack body truncated');
   const decoded=await decodePack(bytes,pack.sha256);
   if(JSON.stringify([...decoded.keys()])!==JSON.stringify(pack.blobs))throw Error('Pack membership mismatch');
   return decoded;
  }finally{clearTimeout(timer);controller.abort();if(reader)await reader.cancel().catch(()=>{});}
 }
}
