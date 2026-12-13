import fs from 'node:fs/promises';
import path from 'node:path';
import {randomUUID} from 'node:crypto';
import {fileURLToPath} from 'node:url';
import {inside} from './static-security.mjs';
import {verifySignedRelease} from '../web/release-signature.mjs';
import {validateReleaseFreshness} from '../web/release-freshness.mjs';
if(process.argv.length!==5) throw Error('Usage: node scripts/activate-production.mjs <external-state-directory> <public-key.der> <staged-directory>');
const project=await fs.realpath(fileURLToPath(new URL('../',import.meta.url)));
const state=await fs.realpath(process.argv[2]);
const stage=await fs.realpath(process.argv[4]);
if([state,stage].some(dir=>inside(project,dir)||inside(dir,project))||inside(stage,state)||inside(state,stage)) throw Error('State and stage must be separate external directories');
const key=await fs.readFile(process.argv[3]);
const lock=path.join(state,'activation.lock');
await fs.mkdir(lock);
try{
  const envelope=JSON.parse(await fs.readFile(path.join(stage,'assets/distribution/release.signed.json'),'utf8'));
  const release=await verifySignedRelease(envelope,key);
  validateReleaseFreshness(release);
  const ready=JSON.parse(await fs.readFile(path.join(stage,'.production-ready'),'utf8'));
  if(ready.schema!==1||ready.releaseVersion!==release.releaseVersion) throw Error('Incomplete stage');
  const pointer=path.join(state,'active.json');
  let old;
  try{old=JSON.parse(await fs.readFile(pointer,'utf8'));}catch(error){if(error.code!=='ENOENT')throw error;}
  if(old&&(!Number.isSafeInteger(old.sequence)||release.sequence<=old.sequence)) throw Error('Activation sequence must increase');
  const temp=pointer+'.'+randomUUID()+'.tmp';
  try{
    await fs.writeFile(temp,JSON.stringify({schema:1,sequence:release.sequence,releaseVersion:release.releaseVersion,stage}),{flag:'wx'});
    await fs.rename(temp,pointer);
  }finally{await fs.rm(temp,{force:true});}
  console.log('Selected production stage; running backend will verify and reload:',stage);
}finally{await fs.rmdir(lock);}
