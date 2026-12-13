// Sign the exact UTF-8 payload, not a reserialized JSON object.
export async function verifySignedRelease(envelope,publicKey){
  if(envelope?.schema!==1 || typeof envelope.payload!=='string' ||
     typeof envelope.signature!=='string' || !/^[0-9a-f]{128}$/.test(envelope.signature))
    throw Error('Invalid signed release envelope');
  if(!publicKey) throw Error('Release trust key is missing');
  const key=await crypto.subtle.importKey('spki',publicKey,{name:'Ed25519'},false,['verify']);
  const signature=Uint8Array.from(envelope.signature.match(/../g),v=>parseInt(v,16));
  if(!await crypto.subtle.verify('Ed25519',key,signature,new TextEncoder().encode(envelope.payload)))
    throw Error('Release signature mismatch');
  return JSON.parse(envelope.payload);
}
