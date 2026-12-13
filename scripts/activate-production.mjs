import fs from 'node:fs/promises';
import path from 'node:path';
import {randomUUID} from 'node:crypto';
import {fileURLToPath} from 'node:url';
import {inside} from './static-security.mjs';
import {verifyProductionStage} from './verify-production-stage.mjs';
if(process.argv.length!==5) throw Error('Usage: node scripts/activate-production.mjs <external-state-directory> <public-key.der> <staged-directory>');
const project=await fs.realpath(fileURLToPath(new URL('../',import.meta.url)));
const state=await fs.realpath(process.argv[2]);
const stage=await fs.realpath(process.argv[4]);
if([state,stage].some(dir=>inside(project,dir)||inside(dir,project))||inside(stage,state)||inside(state,stage)) throw Error('State and stage must be separate external directories');
const key=await fs.readFile(process.argv[3]);
const lock=path.join(state,'activation.lock');
await fs.mkdir(lock);
try{
  const release=await verifyProductionStage(stage,key);
  const pointer=path.join(state,'active.json');
  let floor;
  try{floor=JSON.parse(await fs.readFile(path.join(state,'accepted.json'),'utf8'));if(!floor||floor.schema!==1||!Number.isSafeInteger(floor.sequence)||floor.sequence<1||!/^[0-9a-f]{64}$/.test(floor.releaseVersion))throw Error('Invalid accepted release state');}catch(error){if(error.code!=='ENOENT')throw error;}
  if(floor&&release.sequence<=floor.sequence)throw Error('Activation sequence must exceed accepted release');
  let old;
  try{old=JSON.parse(await fs.readFile(pointer,'utf8'));if(!old||old.schema!==1||!Number.isSafeInteger(old.sequence)||old.sequence<1)throw Error('Invalid activation state');}catch(error){if(error.code!=='ENOENT')throw error;}
  if(old&&(!Number.isSafeInteger(old.sequence)||release.sequence<=old.sequence)) throw Error('Activation sequence must increase');
  const history=old?[old,...(Array.isArray(old.history)?old.history:[])].slice(0,3).map(({schema,sequence,releaseVersion,stage})=>({schema,sequence,releaseVersion,stage})):[];
  const temp=pointer+'.'+randomUUID()+'.tmp';
  try{
    await fs.writeFile(temp,JSON.stringify({schema:1,sequence:release.sequence,releaseVersion:release.releaseVersion,stage,history}),{flag:'wx'});
    await fs.rename(temp,pointer);
  }finally{await fs.rm(temp,{force:true});}
  console.log('Selected production stage; running backend will verify and reload:',stage);
}finally{await fs.rmdir(lock);}
