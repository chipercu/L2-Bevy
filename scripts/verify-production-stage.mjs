import {validatePackIndex} from '../web/l2pack-index.mjs';
import {decodePack} from '../web/l2pack.mjs';
import fs from 'node:fs/promises';
import {createHash} from 'node:crypto';
import {validateManifest} from '../web/asset-manifest.mjs';
import {validateRelease} from '../web/client-release.mjs';
import {createReadStream} from 'node:fs';
import path from 'node:path';
import {productionPath,validateBootstrapRecords,productionTrustBytes} from './production-policy.mjs';
import {inside} from './static-security.mjs';
import {verifySignedRelease} from '../web/release-signature.mjs';
import {validateReleaseFreshness} from '../web/release-freshness.mjs';

export function sameFileStat(a,b){
  return !!a&&!!b&&b.isFile()&&['dev','ino','size','mtimeNs','ctimeNs'].every(k=>a[k]===b[k]);
}

export async function verifyProductionStage(root,key){
async function readMetadata(name){
  const target=path.join(root,name);
  if(await fs.realpath(target)!==target||!(await fs.stat(target)).isFile()) throw Error('Invalid production metadata: '+name);
  return fs.readFile(target);
}
const ready=JSON.parse(await readMetadata('.production-ready'));
const descriptorBytes=await readMetadata('assets/distribution/release.signed.json');
const envelope=JSON.parse(descriptorBytes);
const release=await verifySignedRelease(envelope,key);
validateReleaseFreshness(release);
if(ready.schema!==1||!/^[0-9a-f]{64}$/.test(ready.releaseVersion)||release.releaseVersion!==ready.releaseVersion) throw Error('Incomplete production stage');
if(release.schema!==2) throw Error('Expected schema 2');
const snapshot=await validateManifest(release.manifest);
await validateRelease(release,snapshot.version);
const transport=release.transport===undefined?null:validatePackIndex(release.transport,snapshot);
const verifiedPaths=new Set();
const verifiedStats=new Map();
const bootstrapBytes=new Map();
async function verifyFile(name,record){
  if(productionPath('/'+name)!==name) throw Error('Forbidden production file: '+name);
  if(verifiedPaths.has(name)) return;
  const target=path.join(root,name);
  const real=await fs.realpath(target);
  if(real!==target||!inside(root,real)) throw Error('Invalid production path: '+name);
  const stat=await fs.stat(real,{bigint:true});
  if(!stat.isFile()||stat.size!==BigInt(record.bytes)) throw Error('Invalid production file: '+name);
  const hash=createHash('sha256');
  let bytes=0;
  for await(const chunk of createReadStream(real)){hash.update(chunk);bytes+=chunk.length;}
  if(bytes!==record.bytes||hash.digest('hex')!==record.sha256) throw Error('Invalid production file: '+name);
  const after=await fs.stat(real,{bigint:true});
  if(!sameFileStat(stat,after))throw Error('Production file changed during verification: '+name);
  verifiedStats.set(name,after);
  verifiedPaths.add(name);
}
for(const record of validateBootstrapRecords(release.bootstrap,!!transport)){
  await verifyFile(record.name,record);
  const bytes=await fs.readFile(path.join(root,record.name));
  if(bytes.length!==record.bytes||createHash('sha256').update(bytes).digest('hex')!==record.sha256)throw Error('Invalid bootstrap file: '+record.name);
  if(record.name==='release-trust.mjs'&&!bytes.equals(productionTrustBytes(key)))throw Error('Production bootstrap trust key mismatch');
  bootstrapBytes.set(record.name,bytes);
}
for(const record of snapshot.index.values()) await verifyFile('assets/distribution/blobs/'+record.sha256.slice(0,2)+'/'+record.sha256,record);
for(const pack of transport?.packs??[]){
  const name='assets/distribution/packs/'+pack.sha256+'.l2pack';
  await verifyFile(name,pack);
  const decoded=await decodePack(await fs.readFile(path.join(root,name)),pack.sha256);
  if(JSON.stringify([...decoded.keys()])!==JSON.stringify(pack.blobs))throw Error('Pack membership mismatch');
}
for(const record of release.files) await verifyFile('assets/distribution/releases/'+release.releaseVersion+'/'+record.name,record);
validateReleaseFreshness(release);
return {root,verifiedPaths,verifiedStats,descriptorBytes,bootstrapBytes,sequence:release.sequence,releaseVersion:release.releaseVersion,expiresAt:release.expiresAt};
}
