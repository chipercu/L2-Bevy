import fs from 'node:fs/promises';
import path from 'node:path';
import {createHash,generateKeyPairSync,sign} from 'node:crypto';
import {productionBootstrapFiles,productionTrustBytes} from './production-policy.mjs';
const base=path.resolve(process.argv[2]);
const root=path.join(base,'releases/release-0001');
await fs.mkdir(root,{recursive:true});
await fs.mkdir(path.join(base,'trust'));
await fs.mkdir(path.join(base,'state'));
await fs.mkdir(path.join(root,'assets/distribution'),{recursive:true});
    const digest=bytes=>createHash('sha256').update(bytes).digest('hex');
    const asset=Buffer.from('terrain');
    const assets=[{path:'world/height.bin',bytes:asset.length,sha256:digest(asset)}];
    const contentVersion=digest(JSON.stringify(assets));
    const manifest={schema:1,contentVersion,assets};
    const engine=[Buffer.from('export default 0'),Buffer.from([0,97,115,109])];
    const files=['l2_bevy.js','l2_bevy_bg.wasm'].map((name,i)=>({name,bytes:engine[i].length,sha256:digest(engine[i])}));
    const releaseVersion=digest(JSON.stringify({contentVersion,files}));
    const blob=path.join(root,'assets/distribution/blobs',assets[0].sha256.slice(0,2),assets[0].sha256);
    await fs.mkdir(path.dirname(blob),{recursive:true});
    await fs.writeFile(blob,asset);
    const engineDir=path.join(root,'assets/distribution/releases',releaseVersion);
    await fs.mkdir(engineDir,{recursive:true});
    for(let i=0;i<files.length;i++) await fs.writeFile(path.join(engineDir,files[i].name),engine[i]);
    const {privateKey,publicKey}=generateKeyPairSync('ed25519');
    const keyPath=path.join(base,'trust/public.der');
    await fs.writeFile(keyPath,publicKey.export({format:'der',type:'spki'}));
    const descriptor=path.join(root,'assets/distribution/release.signed.json');
    const now=Date.now();
    const envelopeFor=metadata=>{
      const payload=JSON.stringify(metadata);
      return {schema:1,payload,signature:sign(null,Buffer.from(payload),privateKey).toString('hex')};
    };
    const htmlTemplate='production<script type="module" src="./bootstrap.mjs"></script>';
    const bootstrap=[];
    for(const name of productionBootstrapFiles){
      const bytes=name==='release-trust.mjs'?productionTrustBytes(publicKey.export({format:'der',type:'spki'})):Buffer.from(name==='index.html'?htmlTemplate:'fixture '+name);
      await fs.writeFile(path.join(root,name),bytes);
      bootstrap.push({name,bytes:bytes.length,sha256:digest(bytes)});
    }
    const envelope=envelopeFor({bootstrap,schema:2,manifest,contentVersion,files,releaseVersion,sequence:1,issuedAt:now,expiresAt:now+3600000});
    await fs.writeFile(descriptor,JSON.stringify(envelope));

await fs.writeFile(path.join(root,'.production-ready'),JSON.stringify({schema:1,releaseVersion}));
const next=path.join(base,'releases/release-0002');
await fs.cp(root,next,{recursive:true});
await fs.writeFile(path.join(next,'assets/distribution/release.signed.json'),JSON.stringify(envelopeFor({...JSON.parse(envelope.payload),sequence:2})));
