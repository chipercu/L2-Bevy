import {exportTemp} from '../../scripts/export-temp.mjs';
import {Worker} from 'node:worker_threads';
import os from 'node:os';import fs from 'node:fs';import path from 'node:path';
import {inventory,regionDependencies} from './extract.mjs';
export const limits={workers:Math.min(8,os.availableParallelism()),memoryBudgetGB:12};
const budget=12*1024**3;
function laneWorker(){const w=new Worker(new URL('./worker.mjs',import.meta.url),{resourceLimits:{maxOldGenerationSizeMb:768,maxYoungGenerationSizeMb:64}});let pending=null,dead=null;w.on('message',m=>{const p=pending;pending=null;if(p)m.state==='done'?p.resolve(m.report):p.reject(Error(m.error));});const fail=e=>{dead=e;if(pending){pending.reject(e);pending=null;}};w.on('error',fail);w.on('exit',c=>fail(Error(`Worker exited ${c}`)));return {task(data){return new Promise((resolve,reject)=>{if(dead)return reject(dead);if(pending)return reject(Error('Worker busy'));pending={resolve,reject};w.postMessage(data);});},close:()=>w.terminate()};}
// Standalone archive exports keep only explicitly requested outputs.
export async function parallelRun(a,progress=()=>{}){
 const output=path.resolve(a.output);
 fs.mkdirSync(output,{recursive:true});
 const job=exportTemp(output,'extract');
 try{
   const result=await extractPackages({...a,output:job.dir},progress);
   for(const report of result.reports??[result]){
     const old=report.output;
     report.output=path.join(output,path.relative(job.dir,old));
     const file=path.join(old,"report.json");
     const doc=JSON.parse(fs.readFileSync(file));
     fs.writeFileSync(file,JSON.stringify({...doc,output:report.output},null,2));
   }
   for(const file of fs.readdirSync(job.dir,{recursive:true,withFileTypes:true})){
     if(!file.isFile())continue;
     const src=path.join(file.parentPath,file.name),relative=path.relative(job.dir,src);
     if(relative==='texture-registry.json')continue;
     const dest=path.join(output,relative);
     for(let dir=path.dirname(dest);dir!==output;dir=path.dirname(dir)){
       if(path.dirname(dir)===dir||fs.lstatSync(dir,{throwIfNoEntry:false})?.isSymbolicLink())throw Error("Invalid export directory");
     }
     fs.mkdirSync(path.dirname(dest),{recursive:true});
     fs.renameSync(src,dest);
   }
   const registry=path.join(job.dir,'texture-registry.json');
   if(fs.existsSync(registry)){
     const target=path.join(output,'texture-registry.json');
     const fresh=JSON.parse(fs.readFileSync(registry));
     const packages=new Set(fresh.map(r=>r.ref.split('.')[0].toLowerCase()));
     const other=fs.existsSync(target)?JSON.parse(fs.readFileSync(target)).filter(r=>!packages.has(r.ref.split('.')[0].toLowerCase())):[];
     fs.writeFileSync(registry,JSON.stringify([...other,...fresh]));
     fs.renameSync(registry,target);
   }
   return result;
 }finally{job.close();}
}
async function extractPackages(a,progress){
 const started=Date.now();let taskStats=null;const maps=Array.isArray(a.maps)?[...new Set(a.maps)]:[a.map];const available=inventory(a.client).filter(f=>/\.unr$/i.test(f)).map(f=>path.basename(f));if(!maps.length||maps.length>1000||maps.some(m=>!available.includes(m)))throw Error('Invalid map selection');
 const all=inventory(a.client);const scope=a.textureScope==='all'?'all':'region';const dependencyScan=a.modes?.includes('textures')&&scope==='region'?regionDependencies(all,maps):null;const files=dependencyScan?dependencyScan.files:all.filter(f=>/\.utx$/i.test(f));const names=new Set();for(const f of files){const n=path.parse(f).name.toLowerCase();if(names.has(n))throw Error('Ambiguous texture package: '+n);names.add(n);}
 let registry=null,cached=0;const pool=Array.from({length:a.modes?.includes('textures')?Math.max(1,Math.min(limits.workers,files.length)):1},laneWorker);
 try{if(a.modes?.includes('textures')){
 const results=new Array(files.length);let next=0,done=0,active=0,failure=null;
 const update=()=>progress({phase:'textures',completed:done,total:files.length,cachedPackages:cached,activeWorkers:active,...limits,rssBytes:process.memoryUsage.rss()});
 async function lane(w){while(!failure&&next<files.length){if(process.memoryUsage.rss()>budget*.8){failure=Error('Memory admission threshold exceeded');break;}const i=next++;active++;update();try{const r=await w.task({kind:'texture',file:files[i],output:a.output,texturePolicy:a.texturePolicy,textureProfile:a.textureProfile});results[i]=r.records;cached+=Number(r.cached);done++;}catch(e){failure=e;}finally{active--;update();}}}
 await Promise.all(pool.map(lane));if(failure)throw failure;const fresh=results.flat();taskStats={packages:files.length,cachedPackages:cached,total:fresh.length,success:fresh.filter(r=>!r.error).length,failed:fresh.filter(r=>r.error).length};registry=fresh;fs.mkdirSync(a.output,{recursive:true});const target=path.join(a.output,'texture-registry.json');fs.writeFileSync(target+'.tmp',JSON.stringify(registry,null,2));fs.renameSync(target+'.tmp',target);
 }
 const reports=[];for(const map of maps){progress({phase:'region',map,completed:reports.length,total:maps.length,activeWorkers:1,cachedPackages:cached,...limits,rssBytes:process.memoryUsage.rss()});reports.push(await pool[0].task({...a,map,preparedTextures:registry}));}if(reports.length===1)return {...reports[0],cachedPackages:cached,textureScope:scope,dependencyScan,taskStats,elapsedMs:Date.now()-started};return {reports,cachedPackages:cached,textureScope:scope,dependencyScan,taskStats,elapsedMs:Date.now()-started};
 }finally{await Promise.all(pool.map(w=>w.close()));}
}
