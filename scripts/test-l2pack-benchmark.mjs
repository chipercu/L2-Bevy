import test from 'node:test';
import assert from 'node:assert/strict';
import {sha256} from '../web/asset-manifest.mjs';
import {benchmark} from './benchmark-l2pack.mjs';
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
