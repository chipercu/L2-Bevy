// Private editor storage; never writes original assets.
const hex=b=>Array.from(b,x=>x.toString(16).padStart(2,'0')).join('');
export async function verifyOverlay(geometry,overlay){
 if(!(geometry instanceof Uint8Array)||geometry.length>64*1024*1024||!(overlay instanceof Uint8Array)||overlay.length<64||overlay.length>1000064)throw Error('invalid overlay input');
 if(new TextDecoder().decode(overlay.subarray(0,4))!=='BSE1')throw Error('invalid overlay magic');
 const count=new DataView(overlay.buffer,overlay.byteOffset,overlay.byteLength).getUint32(60,true);
 if(count>10000||overlay.length!==64+100*count)throw Error('invalid overlay size');
 const digest=new Uint8Array(await crypto.subtle.digest('SHA-256',geometry));
 if(hex(digest)!==hex(overlay.subarray(4,36)))throw Error('BSP1 digest mismatch');
 return hex(digest);
}
async function directory(){return (await navigator.storage.getDirectory()).getDirectoryHandle('bsp-edits-v1',{create:true});}
export async function saveOverlay(geometry,overlay){
 const source=geometry.slice(),bytes=overlay.slice();
 const key=await verifyOverlay(source,bytes);
 const file=await (await directory()).getFileHandle(key+'.bse1',{create:true});
 const stream=await file.createWritable();
 try{await stream.write(bytes);await stream.close();}catch(e){try{await stream.abort();}catch{}throw e;}
 return key;
}
export async function loadOverlay(geometry){
 const source=geometry.slice();
 const key=hex(new Uint8Array(await crypto.subtle.digest('SHA-256',source)));
 let file;
 try{file=await (await directory()).getFileHandle(key+'.bse1');}catch(e){if(e.name==='NotFoundError')return null;throw e;}
 const blob=await file.getFile();if(blob.size>1000064)throw Error('overlay size limit');
 const bytes=new Uint8Array(await blob.arrayBuffer());await verifyOverlay(source,bytes);return bytes;
}
