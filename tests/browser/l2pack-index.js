import {test,assert,keys,signRelease} from './harness.js';
import {validatePackIndex} from '../../web/l2pack-index.mjs';
import {validateManifest,sha256} from '../../web/asset-manifest.mjs';

import {verifySignedRelease} from '../../web/release-signature.mjs';
test('signed transport index and membership validation',async()=>{
 const a='a'.repeat(64),b='b'.repeat(64);
 const assets=[{path:'a',bytes:10,sha256:a},{path:'b',bytes:20,sha256:b}];
 const contentVersion=await sha256(new TextEncoder().encode(JSON.stringify(assets)));
 const snapshot=await validateManifest({schema:1,assets,contentVersion});
 const index={schema:1,contentVersion,packs:[{sha256:'c'.repeat(64),bytes:74,blobs:[a]}],loose:[b]};
 const {privateKey,publicKey}=await keys();
 const envelope=await signRelease({transport:index},privateKey);
 const {payload}=envelope,key=publicKey;
 const verified=await verifySignedRelease(envelope,key);
 assert.deepEqual(validatePackIndex(verified.transport,snapshot),index);
 await assert.rejects(verifySignedRelease({...envelope,payload:payload.replace('74','75')},key));
 for(const bad of [{...index,loose:[a]},{...index,loose:[]},{...index,contentVersion:b},{...index,packs:[{...index.packs[0],bytes:75}]},{...index,packs:[{...index.packs[0],blobs:[b,a],bytes:142}],loose:[]}])assert.throws(()=>validatePackIndex(bad,snapshot));
});
