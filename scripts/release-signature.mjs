import {createPrivateKey,sign} from 'node:crypto';
export function signRelease(descriptor,pem){
  const key=createPrivateKey(pem);
  if(key.asymmetricKeyType!=='ed25519') throw Error('Expected Ed25519 private key');
  const payload=JSON.stringify(descriptor);
  return {schema:1,payload,signature:sign(null,Buffer.from(payload,'utf8'),key).toString('hex')};
}
