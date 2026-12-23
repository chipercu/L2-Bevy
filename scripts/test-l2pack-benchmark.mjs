import test from 'node:test';
import assert from 'node:assert/strict';
import {sha256} from '../web/asset-manifest.mjs';
import {spawnSync} from 'node:child_process';
import path from 'node:path';
async function benchmark(...inputRows){
 const args=['benchmark','-'],input=JSON.stringify(inputRows);
 const result=spawnSync(path.resolve('.local/editor-tools/l2-build.exe'),args,{input,encoding:'utf8',windowsHide:true});
 if(result.status!==0)throw result.error||Error(result.stderr);
 return JSON.parse(result.stdout);
}
test('benchmark accounts for partial cache and whole-pack overhead',async()=>{
 const assets=[{path:'a',bytes:10,sha256:'a'.repeat(64)},{path:'b',bytes:20,sha256:'b'.repeat(64)}];
 const contentVersion=await sha256(new TextEncoder().encode(JSON.stringify(assets)));
 const manifest={schema:1,assets,contentVersion};
 const transport={schema:1,contentVersion,packs:[{sha256:'c'.repeat(64),bytes:142,blobs:assets.map(a=>a.sha256)}],loose:[]};
 const {scenarios}=await benchmark(manifest,transport);
 assert.equal(scenarios[0].blobBytes,30);
 assert.equal(scenarios[0].packRequests,1);
 assert.equal(scenarios[0].extraBytes,112);
 assert.equal(scenarios[2].packBytes,0);
 assert.equal(scenarios[3].extraBytes,122);
 assert.equal(scenarios[4].extraBytes,132);
 assert.equal(scenarios[4].clientBytes,10);
 assert.equal(scenarios[1].clientRequests,1);
 assert.equal(scenarios[5].clientExtraBytes,122);
 await assert.rejects(benchmark(manifest,{...transport,packs:[]}),/Incomplete/);
});

test('client avoids mixed required and optional packs',async()=>{
 const assets=[{path:'a',bytes:10,sha256:'a'.repeat(64)},{path:'world/prepared-v1/b',bytes:20,sha256:'b'.repeat(64)}];
 const contentVersion=await sha256(new TextEncoder().encode(JSON.stringify(assets)));
 const transport={schema:1,contentVersion,packs:[{sha256:'c'.repeat(64),bytes:142,blobs:assets.map(a=>a.sha256)}],loose:[]};
 const {scenarios}=await benchmark({schema:1,assets,contentVersion},transport);
 assert.equal(scenarios[1].packBytes,142);
 assert.equal(scenarios[1].clientBytes,10);
 assert.equal(scenarios[1].clientRequests,1);
});

test('release update reuses previous required digests, not optional assets',async()=>{
 const a={path:'a',bytes:10,sha256:'a'.repeat(64)};
 const b={path:'b',bytes:20,sha256:'b'.repeat(64)};
 const c={path:'c',bytes:30,sha256:'d'.repeat(64)};
 async function manifest(assets){return {schema:1,assets,contentVersion:await sha256(new TextEncoder().encode(JSON.stringify(assets)))};}
 const previous=await manifest([a,{...b,path:'world/prepared-v1/b'}]);
 const current=await manifest([a,b,c]);
 const transport={schema:1,contentVersion:current.contentVersion,packs:[{sha256:'c'.repeat(64),bytes:142,blobs:[a.sha256,b.sha256]}],loose:[c.sha256]};
 const {scenarios}=await benchmark(current,transport,previous);
 const update=scenarios.find(s=>s.name==='release-update-launcher');
 assert.equal(update.missing,2);
 assert.equal(update.blobBytes,50);
 assert.equal(update.clientRequests,2);
 assert.equal(update.clientBytes,172);
 const warm=await benchmark(current,transport,current);
 assert.equal(warm.scenarios.at(-1).clientRequests,0);
});
