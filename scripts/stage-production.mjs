import {validatePackIndex} from '../web/l2pack-index.mjs';
import {decodePack} from '../web/l2pack.mjs';
import fs from 'node:fs/promises';
import path from 'node:path';
import {fileURLToPath} from 'node:url';
import {createHash} from 'node:crypto';
import {productionPath,productionTrustBytes,validateBootstrapRecords} from './production-policy.mjs';
import {inside} from './static-security.mjs';
import {verifySignedRelease} from '../web/release-signature.mjs';
import {validateReleaseFreshness} from '../web/release-freshness.mjs';
import {validateManifest} from '../web/asset-manifest.mjs';
import {validateRelease} from '../web/client-release.mjs';
const project=await fs.realpath(fileURLToPath(new URL('../',import.meta.url)));
if(process.argv.length!==4 && !(process.argv.length===5&&process.argv[4]==='--production')) throw Error('Usage: node scripts/stage-production.mjs <public-key.der> <new-external-directory>');
const key=await fs.readFile(process.argv[2]);
const requested=path.resolve(process.argv[3]);
const parent=await fs.realpath(path.dirname(requested));
const dest=path.join(parent,path.basename(requested));
if(inside(project,dest)||inside(dest,project)) throw Error('Stage directory must be separate from project');
const distribution=path.join(project,process.argv[4]==='--production'?'target/release-web/distribution':'assets/distribution');
const envelope=JSON.parse(await fs.readFile(path.join(distribution,'release.signed.json'),'utf8'));
const release=await verifySignedRelease(envelope,key);
validateReleaseFreshness(release);
if(release.schema!==2) throw Error('Expected schema 2');
const snapshot=await validateManifest(release.manifest);
await validateRelease(release,snapshot.version);
const transport=release.transport===undefined?null:validatePackIndex(release.transport,snapshot);
await fs.mkdir(dest); // refuse existing directory; never replace live deployment
async function put(name,bytes){
  if(productionPath('/'+name)!==name) throw Error('Forbidden production file: '+name);
  const target=path.join(dest,name);
  await fs.mkdir(path.dirname(target),{recursive:true});
  await fs.writeFile(target,bytes,{flag:'wx'});
}
async function verified(name,record){
  const source=await fs.realpath(path.join(distribution,name.slice('assets/distribution/'.length)));
  if(!inside(distribution,source)) throw Error('Distribution path escape');
  const bytes=await fs.readFile(source);
  if(bytes.length!==record.bytes||createHash('sha256').update(bytes).digest('hex')!==record.sha256) throw Error('Invalid distribution file: '+name);
  await put(name,bytes);
}
try{
  for(const record of validateBootstrapRecords(release.bootstrap,!!transport)){
    const {name}=record;
    const bytes=name==='release-trust.mjs'
      ? productionTrustBytes(key)
      : await fs.readFile(path.join(project,'web',name));
    if(bytes.length!==record.bytes||createHash('sha256').update(bytes).digest('hex')!==record.sha256) throw Error('Invalid bootstrap file: '+name);
    await put(name,bytes);
  }
  const seen=new Set();
  for(const record of release.manifest.assets){
    if(seen.has(record.sha256)) continue;
    await verified('assets/distribution/blobs/'+record.sha256.slice(0,2)+'/'+record.sha256,record);
    seen.add(record.sha256);
  }
  for(const pack of transport?.packs??[]){
    const name='assets/distribution/packs/'+pack.sha256+'.l2pack';
    await verified(name,pack);
    const decoded=await decodePack(await fs.readFile(path.join(dest,name)),pack.sha256);
    if(JSON.stringify([...decoded.keys()])!==JSON.stringify(pack.blobs))throw Error('Pack membership mismatch');
  }
  for(const record of release.files) await verified('assets/distribution/releases/'+release.releaseVersion+'/'+record.name,record);
  await put('assets/distribution/release.signed.json',Buffer.from(JSON.stringify(envelope)));
  await fs.writeFile(path.join(dest,'.production-ready'),JSON.stringify({schema:1,releaseVersion:release.releaseVersion}),{flag:'wx'});
  console.log('Staged verified release',release.releaseVersion,'in',dest);
}catch(error){
  console.error('Incomplete staging directory; do not deploy:',dest);
  throw error;
}
