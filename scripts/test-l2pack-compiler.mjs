import test from 'node:test';
import assert from 'node:assert/strict';
import fs from 'node:fs/promises';
import os from 'node:os';
import path from 'node:path';
import {sha256} from '../web/asset-manifest.mjs';
import {decodePack} from '../web/l2pack.mjs';
import {promisify} from "node:util";
import {execFile} from "node:child_process";
async function compilePacks(source,out,{maxBytes=16<<20,smallBytes=256<<10}={}){
 const {stdout}=await promisify(execFile)(path.resolve(".local/editor-tools/l2-build.exe"),
   ["packs",source,out,String(maxBytes),String(smallBytes)],{windowsHide:true,maxBuffer:64<<20});
 return JSON.parse(stdout);
}
test('offline compiler deduplicates and preserves source',async()=>{
 const base=await fs.mkdtemp(path.join(os.tmpdir(),'l2pack-'));
 try{
 const source=path.join(base,'distribution');await fs.mkdir(source);
 const assets=[];
 for(const [name,bytes] of [['a',Buffer.from('abc')],['b',Buffer.from('abc')],['c',Buffer.from('def')],['large',Buffer.alloc(300)]]){
 const digest=await sha256(bytes),file=path.join(source,'blobs',digest.slice(0,2),digest);
 await fs.mkdir(path.dirname(file),{recursive:true});await fs.writeFile(file,bytes);
 assets.push({path:name,bytes:bytes.length,sha256:digest});
 }
 const manifest={schema:1,assets,contentVersion:await sha256(Buffer.from(JSON.stringify(assets)))};
 const original=JSON.stringify(manifest);await fs.writeFile(path.join(source,'manifest.json'),original);
 const out=path.join(base,'out'),report=await compilePacks(source,out,{smallBytes:100});
 assert.equal(report.metrics.uniqueBlobs,3);assert.equal(report.metrics.requestsAfter,2);
 assert.equal(report.metrics.indexOverhead,112);
 const pack=report.packs[0];assert.equal((await decodePack(await fs.readFile(path.join(out,pack.sha256+'.l2pack')),pack.sha256)).size,2);
 assert.deepEqual(report,await compilePacks(source,path.join(base,'out2'),{smallBytes:100}));
 await assert.rejects(compilePacks(source,out));
 await assert.rejects(compilePacks(source,path.join(source,'bad')),/outside/);
 assert.equal(await fs.readFile(path.join(source,'manifest.json'),'utf8'),original);
 }finally{await fs.rm(base,{recursive:true,force:true});}
});

test('required aliases claim shared blobs before optional groups in both schemas',async()=>{
 const base=await fs.mkdtemp(path.join(os.tmpdir(),'l2pack-priority-'));
 try{
  const source=path.join(base,'distribution');await fs.mkdir(source);
  const assets=[];
  for(const [name,value] of [['world/prepared-v1/a','shared'],['world/prepared-v1/b','optional'],['core/a','shared'],['core/b','required']]){
   const bytes=Buffer.from(value),digest=await sha256(bytes),file=path.join(source,'blobs',digest.slice(0,2),digest);
   await fs.mkdir(path.dirname(file),{recursive:true});await fs.writeFile(file,bytes);
   assets.push({path:name,bytes:bytes.length,sha256:digest});
  }
  const packages=[{id:'optional',required:false,paths:assets.slice(0,2).map(a=>a.path)},{id:'core',required:true,paths:assets.slice(2).map(a=>a.path)}];
  for(const schema of [1,2]){
   const body=schema===1?assets:{assets,packages};
   const manifest={schema,assets,...(schema===2?{packages}:{}),contentVersion:await sha256(Buffer.from(JSON.stringify(body)))};
   await fs.writeFile(path.join(source,'manifest.json'),JSON.stringify(manifest));
   const report=await compilePacks(source,path.join(base,'out'+schema));
   assert.equal(report.packs.length,2);
   assert.deepEqual(report.packs[0].blobs,assets.slice(2).map(a=>a.sha256).sort());
   assert.deepEqual(report.packs[1].blobs,[assets[1].sha256]);
   assert.equal(report.metrics.uniqueBlobs,3);
  }
 }finally{await fs.rm(base,{recursive:true,force:true});}
});

test('oversized groups retain unaffected digest buckets after insertion and deletion',async()=>{
 const base=await fs.mkdtemp(path.join(os.tmpdir(),'l2pack-stable-'));
 try{
  const source=path.join(base,'distribution');await fs.mkdir(source);
  const assets=[];
  for(let i=0;i<65;i++){
   const bytes=Buffer.from('asset-'+i),digest=await sha256(bytes);
   const file=path.join(source,'blobs',digest.slice(0,2),digest);
   await fs.mkdir(path.dirname(file),{recursive:true});await fs.writeFile(file,bytes);
   assets.push({path:'asset-'+i,bytes:bytes.length,sha256:digest});
  }
  async function build(items,name){
   await fs.writeFile(path.join(source,'manifest.json'),JSON.stringify({schema:1,assets:items,contentVersion:await sha256(Buffer.from(JSON.stringify(items)))}));
   return compilePacks(source,path.join(base,name),{maxBytes:256});
  }
  const before=await build(assets.slice(0,64),'before');
  const after=await build(assets,'after');
  const prefix=assets[64].sha256[0];
  const unaffected=before.packs.filter(p=>p.blobs.every(d=>d[0]!==prefix));
  assert.ok(unaffected.length>0);
  for(const p of unaffected)assert.ok(after.packs.some(q=>q.sha256===p.sha256));
  assert.ok(after.packs.every(p=>p.bytes<=256));
  assert.deepEqual(after.packs.flatMap(p=>p.blobs).sort(),assets.map(a=>a.sha256).sort());
  const restored=await build(assets.slice(0,64),'restored');
  assert.deepEqual(restored,before);
 }finally{await fs.rm(base,{recursive:true,force:true});}
});
