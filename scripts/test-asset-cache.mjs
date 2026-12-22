import test from 'node:test';
import assert from 'node:assert/strict';
import {sha256, validateManifest} from '../web/asset-manifest.mjs';
import {AssetCache} from '../web/asset-cache.mjs';
const bytes = new TextEncoder().encode('hello');
const record = {path:'world/test.bin',bytes:5,sha256:await sha256(bytes)};
const manifest = async assets => ({schema:1,assets,contentVersion:await sha256(new TextEncoder().encode(JSON.stringify(assets)))});
test('manifest rejects duplicates, traversal and wrong version',async()=>{
  await validateManifest(await manifest([record]));
  await assert.rejects(validateManifest(await manifest([record,record])));
  await assert.rejects(validateManifest(await manifest([{...record,path:'../test'}])));
  await assert.rejects(validateManifest({...await manifest([record]),contentVersion:'0'.repeat(64)}));
});
test('HTTP fallback deduplicates requests and rejects corrupt data',async()=>{
  const snapshot = await validateManifest(await manifest([record]));
  let calls=0;
  const cache=new AssetCache(snapshot,null,async()=>{calls++;return new Response(bytes);});
  const [a,b]=await Promise.all([cache.read(record.path),cache.read(record.path)]);
  assert.equal(calls,1);
  assert.notEqual(a,b);
  assert.deepEqual(new Uint8Array(a),bytes);
  const bad=new AssetCache(snapshot,null,async()=>new Response('wrong'));
  await assert.rejects(bad.read(record.path),/integrity/);
});

import {installAssetFetch} from '../web/asset-fetch.mjs';
test('transport isolates snapshot reads and preserves unrelated requests',async()=>{
  const paths=[];
  const native=async()=>new Response('native');
  const target={fetch:native,location:new URL('https://example.test/')};
  const restore=installAssetFetch({read:async path=>{paths.push(path);return bytes.buffer.slice(0);}},target);
  assert.equal(await (await target.fetch('/assets/world/test.bin')).text(),'hello');
  assert.equal(await (await target.fetch('/pkg/client.wasm')).text(),'native');
  assert.equal(await (await target.fetch('https://other.test/assets/test.bin')).text(),'native');
  assert.equal(await (await target.fetch('/assets/distribution/manifest.json')).text(),'native');
  assert.deepEqual(paths,['world/test.bin']);
  restore();
  assert.equal(target.fetch,native);
});

test('version changes reuse unchanged blobs and isolate old snapshots',async()=>{
  const files=new Map();
  const directory={async getFileHandle(key,options){
    if (!files.has(key) && !options?.create) throw Object.assign(Error('missing'),{name:'NotFoundError'});
    return {async getFile(){return new Blob([files.get(key)]);},async createWritable(){
      let staged;return {async write(data){staged=data.slice(0);},async close(){files.set(key,staged);},async abort(){}};
    }};
  }};
  const changed=new TextEncoder().encode('world');
  const next={...record,sha256:await sha256(changed)};
  const shared={...record,path:'world/shared.bin'};
  let calls=0;
  const fetcher=async url=>{calls++;return new Response(url.endsWith(next.sha256)?changed:bytes);};
  const old=new AssetCache(await validateManifest(await manifest([record,shared])),directory,fetcher);
  const fresh=new AssetCache(await validateManifest(await manifest([next,shared])),directory,fetcher);
  await old.read(record.path);
  assert.equal(new TextDecoder().decode(await fresh.read(shared.path)),'hello');
  assert.equal(new TextDecoder().decode(await fresh.read(next.path)),'world');
  assert.equal(new TextDecoder().decode(await old.read(record.path)),'hello');
  assert.equal(calls,2);
  files.set(next.sha256,bytes.buffer.slice(0));
  assert.equal(new TextDecoder().decode(await fresh.read(next.path)),'world');
  assert.equal(calls,3);
  assert.equal(fresh.stats.storageErrors,1);
});

import {AssetScheduler} from '../web/asset-scheduler.mjs';
test('scheduler waits for byte budget and admits oversized jobs alone',async()=>{
  const scheduler=new AssetScheduler({concurrency:2,budget:10});
  let release;
  const gate=new Promise(resolve=>{release=resolve;});
  const first=scheduler.run(8,()=>gate);
  const second=scheduler.run(8,()=>2);
  const third=scheduler.run(20,()=>3);
  assert.equal(scheduler.status().active,1);
  assert.equal(scheduler.status().queued,2);
  release(1);
  assert.deepEqual(await Promise.all([first,second,third]),[1,2,3]);
  await new Promise(resolve=>setTimeout(resolve,0));
  assert.equal(scheduler.status().activeBytes,0);
});

test('schema 2 binds package policy to version and validates coverage',async()=>{
  const streamed={...record,path:'world/prepared-v1/test.l2c'};
  const assets=[record,streamed];
  const packages=[{id:'core',required:true,paths:[record.path]},
    {id:'streaming-content',required:false,paths:[streamed.path]}];
  const v2=async packages=>({schema:2,assets,packages,
    contentVersion:await sha256(new TextEncoder().encode(JSON.stringify({assets,packages})))});
  const valid=await v2(packages);
  const snapshot=await validateManifest(valid);
  assert.deepEqual(new AssetCache(snapshot,null).installationPlan(),[record]);
  await assert.rejects(validateManifest({...valid,packages:[packages[0],{...packages[1],required:true}]}));
  await assert.rejects(validateManifest(await v2([packages[0]])));
  await assert.rejects(validateManifest(await v2([packages[0],{...packages[1],paths:[record.path,streamed.path]}])));
});

test('installation receipt requires all mandatory blobs to be verified',async()=>{
  const snapshot=await validateManifest(await manifest([record]));
  const files=new Map();
  const directory={
    async getDirectoryHandle(){return this;},
    async getFileHandle(key,options){
      if (!files.has(key) && !options?.create) throw Object.assign(Error('missing'),{name:'NotFoundError'});
      return {async getFile(){return new Blob([files.get(key)]);},async createWritable(){
        let staged;return {async write(data){staged=data;},async close(){files.set(key,staged);},async abort(){}};
      }};
    }
  };
  const cache=new AssetCache(snapshot,directory,async()=>new Response(bytes));
  await assert.rejects(cache.finishInstallation(),/not been verified/);
  await cache.installOne(record.path);
  assert.equal(await cache.finishInstallation(),true);
  const receipt=JSON.parse(files.get(snapshot.version+'.json'));
  assert.equal(receipt.version,snapshot.version);
  assert.equal(receipt.assets,1);
});

import {validateRelease} from '../web/client-release.mjs';
test('release binds engine files to content version',async()=>{
  const contentVersion='a'.repeat(64);
  const files=['l2_bevy.js','l2_bevy_bg.wasm'].map(name=>({name,bytes:5,sha256:record.sha256}));
  const releaseVersion=await sha256(new TextEncoder().encode(JSON.stringify({contentVersion,files})));
  const release={schema:1,releaseVersion,contentVersion,files};
  assert.equal(await validateRelease(release,contentVersion),'/assets/distribution/releases/'+releaseVersion+'/l2_bevy.js');
  await assert.rejects(validateRelease(release,'b'.repeat(64)));
  await assert.rejects(validateRelease({...release,files:[{...files[0],bytes:6},files[1]]},contentVersion));
});

import {installEngineFile,estimateEngine} from '../web/client-release.mjs';
test('engine installation reuses verified bytes and repairs corruption',async()=>{
  let stored,calls=0;
  const directory={async getFileHandle(key,options){
    assert.equal(key,record.sha256);
    if (!stored && !options?.create) throw Error('missing');
    return {async getFile(){return new Blob([stored]);},async createWritable(){
      let staged;return {async write(data){staged=data;},async close(){stored=staged;},async abort(){}};
    }};
  }};
  const fetcher=async()=>{calls++;return new Response(bytes);};
  const release={files:[record]};
  assert.equal(await estimateEngine(release,directory),5);
  await installEngineFile(record,'/engine',directory,fetcher);
  assert.equal(await estimateEngine(release,directory),0);
  assert.deepEqual(new Uint8Array(await installEngineFile(record,'/engine',directory,fetcher)),bytes);
  assert.equal(calls,1);
  stored=new TextEncoder().encode('wrong');
  await installEngineFile(record,'/engine',directory,fetcher);
  assert.equal(calls,2);
  stored=undefined;
  await assert.rejects(installEngineFile(record,'/engine',directory,async()=>new Response('wrong')),/integrity/);
});

test('queue timeout never cancels active job or executes expired job',async()=>{
  const scheduler=new AssetScheduler({concurrency:1,queueTimeoutMs:20});
  let release,ran=false;
  const active=scheduler.run(1,()=>new Promise(resolve=>{release=resolve;}));
  const queued=scheduler.run(1,()=>{ran=true;});
  await assert.rejects(queued,/queue timeout/);
  assert.equal(scheduler.status().active,1);
  assert.equal(scheduler.status().queueTimeouts,1);
  assert.equal(scheduler.status().queued,0);
  release(7);
  assert.equal(await active,7);
  assert.equal(await scheduler.run(1,()=>8),8);
  assert.equal(ran,false);
});

test('HTTP timeout aborts transfer and permits retry',async()=>{
  let calls=0;
  const cache=new AssetCache(await validateManifest(await manifest([record])),null,async(url,{signal})=>{
    if (++calls>1) return new Response(bytes);
    return new Promise((resolve,reject)=>signal.addEventListener('abort',()=>reject(signal.reason),{once:true}));
  });
  cache.httpTimeoutMs=20;
  await assert.rejects(cache.read(record.path),/HTTP timeout/);
  assert.equal(cache.stats.httpTimeouts,1);
  assert.deepEqual(new Uint8Array(await cache.read(record.path)),bytes);
  assert.equal(calls,2);
});

import {readHttp} from '../web/http-transfer.mjs';
test('bootstrap deadline includes response body',async()=>{
  await assert.rejects(readHttp('/manifest',{json:true,timeoutMs:20,kind:'Manifest',fetcher:async(url,{signal})=>({
    ok:true,json:()=>new Promise((resolve,reject)=>signal.addEventListener('abort',()=>reject(signal.reason),{once:true}))
  })}),/Manifest HTTP timeout/);
  assert.deepEqual(await readHttp('/manifest',{json:true,fetcher:async()=>new Response('{"ok":true}')}),{ok:true});
});

import {tryExclusiveStorage,storageLockName} from '../web/asset-session.mjs';
import {scanInventory} from '../web/asset-inventory.mjs';
test('maintenance gate refuses unavailable and busy locks',async()=>{
  let calls=0;
  const task=async()=>++calls;
  assert.deepEqual(await tryExclusiveStorage(task,null),{state:'unsupported'});
  const locks={request:async(name,options,callback)=>{
    assert.equal(name,storageLockName);
    assert.deepEqual(options,{mode:'exclusive',ifAvailable:true});
    return callback(null);
  }};
  assert.deepEqual(await tryExclusiveStorage(task,locks),{state:'busy'});
  assert.equal(calls,0);
  locks.request=async(name,options,callback)=>callback({name});
  assert.deepEqual(await tryExclusiveStorage(task,locks),{state:'completed',result:1});
});
test('inventory excludes retained hashes and ignores metadata',async()=>{
  const retained=record.sha256, outside='f'.repeat(64);
  const file=size=>({kind:'file',getFile:async()=>({size})});
  const root={getDirectoryHandle:async name=>({async *entries(){
    if(name==='l2-assets-v1') {
      yield [retained,file(5)];
      yield [outside,file(9)];
      yield ['manifest.json',file(100)];
    }
  }})};
  const result=await scanInventory(root,{assets:new Set([retained]),engine:new Set()});
  assert.equal(result.complete,true);
  assert.equal(result.assets.files,2);
  assert.equal(result.assets.bytes,14);
  assert.equal(result.assets.outsideReleaseFiles,1);
  assert.equal(result.assets.outsideReleaseBytes,9);
  assert.equal(result.engine.files,0);
});

import {openRelease} from '../web/client-release.mjs';
test('release discovery pins current and validates distinct previous snapshot',async()=>{
  async function descriptor(assets) {
    const snapshot=await manifest(assets);
    const contentVersion=snapshot.contentVersion;
    const files=['l2_bevy.js','l2_bevy_bg.wasm'].map(name=>({name,bytes:5,sha256:record.sha256}));
    const releaseVersion=await sha256(new TextEncoder().encode(JSON.stringify({contentVersion,files})));
    return {schema:2,contentVersion,releaseVersion,files,manifest:snapshot};
  }
  const old=await descriptor([record]);
  const current=await descriptor([{...record,path:'world/new.bin'}]);
  let value={...current,previous:old},calls=0;
  const fetcher=async()=>{calls++;return new Response(JSON.stringify(value));};
  const release=await openRelease({includePrevious:true,fetcher});
  assert.equal(calls,1);
  assert.equal(release.manifest.contentVersion,current.contentVersion);
  assert.equal(release.previous.manifest.contentVersion,old.contentVersion);
  value={...current,previous:current};
  await assert.rejects(openRelease({includePrevious:true,fetcher}),/Invalid previous release/);
  value={...current,previous:{...old,manifest:current.manifest}};
  await assert.rejects(openRelease({includePrevious:true,fetcher}));
  assert.equal((await openRelease({fetcher})).previous,null);
});

import {openAssetManager} from '../web/asset-manager.mjs';
test('worker failure recovers concurrent reads on pinned snapshot',async()=>{
  let calls=0,terminated=0;
  const worker={
    postMessage({id,operation}){
      if(operation==='init') queueMicrotask(()=>this.onmessage({data:{id,status:true}}));
      else if(operation==='read') queueMicrotask(()=>this.onerror());
    },
    terminate(){terminated++;}
  };
  const manager=await openAssetManager(await manifest([record]),{
    createWorker:()=>worker,
    fetcher:async url=>{calls++;assert.ok(url.endsWith(record.sha256));return new Response(bytes);}
  });
  try {
    assert.equal(manager.mode,'worker');
    const results=await Promise.all([manager.read(record.path),manager.read(record.path)]);
    for(const result of results) assert.deepEqual(new Uint8Array(result),bytes);
    assert.notEqual(results[0],results[1]);
    assert.equal(calls,1);
    assert.ok(terminated>0);
    const status=await manager.status();
    assert.equal(status.mode,'main');
    assert.equal(status.recoveries,1);
    assert.equal(status.version,(await manifest([record])).contentVersion);
  } finally {manager.close();}
  await assert.rejects(manager.read(record.path),/closed/);
});
test('worker resource error does not trigger global fallback',async()=>{
  const worker={
    postMessage({id,operation}){
      queueMicrotask(()=>this.onmessage({data:operation==='init'?{id,status:true}:{id,error:'Asset missing'}}));
    },terminate(){}
  };
  const manager=await openAssetManager(await manifest([record]),{createWorker:()=>worker,fetcher:async()=>{throw Error('Unexpected HTTP');}});
  try {
    await assert.rejects(manager.read(record.path),/Asset missing/);
    assert.equal(manager.mode,'worker');
  } finally {manager.close();}
});

import {promises as fs} from 'node:fs';
import {tmpdir} from 'node:os';
import path from 'node:path';
import {execFile} from 'node:child_process';
import {promisify} from 'node:util';
test('publisher retains previous distinct release across A B B C',async()=>{
  const root=await fs.mkdtemp(path.join(tmpdir(),'l2-publish-test-'));
  try {
    for(const dir of ['scripts','assets/world/regions/17_22/terrain','web/pkg']) await fs.mkdir(path.join(root,dir),{recursive:true});
  await fs.mkdir(path.join(root,'.local/editor-tools'),{recursive:true});
  await fs.copyFile(new URL('../.local/editor-tools/l2-build.exe',import.meta.url),path.join(root,'.local/editor-tools/l2-build.exe'));
    for(const name of ['publish-assets.mjs','release-textures.mjs'])
      await fs.copyFile(new URL(name,import.meta.url),path.join(root,'scripts',name));
    await fs.mkdir(path.join(root,'web/pkg/snippets/example'),{recursive:true});
    await fs.writeFile(path.join(root,'web/pkg/snippets/example/inline0.js'),'export const fixture=1;');
    await fs.writeFile(path.join(root,'web/pkg/l2_bevy.js'),"import './snippets/example/inline0.js';");
    await fs.writeFile(path.join(root,'web/pkg/l2_bevy_bg.wasm'),'fixture wasm');
    const source=path.join(root,'assets/world/regions/17_22/terrain/height.bin');
    for(const extra of ['assets/world/bsp/chunks-backup-a/draft.json','assets/world/bsp/visual-preview/editor.bin',
      'assets/shaders/bsp_split.wgsl','assets/world/regions/17_22/terrain/edits.json','assets/world/regions/17_22/height.bin','assets/terrain/materials/17_22/mask0.png',
      'content/world/regions/17_22/terrain/height.bin','data/cache/test.glb',
      'assets/materials/'+'b'.repeat(64)+'.json','assets/textures/'+'c'.repeat(64)+'.ktx2',
      'assets/meshes/'+'a'.repeat(64)+'.l2m','assets/registry/'+'b'.repeat(64)+'.json']){
      await fs.mkdir(path.dirname(path.join(root,extra)),{recursive:true});
      await fs.writeFile(path.join(root,extra),'private');
    }
    const terrain='world/regions/17_22/terrain/';
    const core=['shaders/sky.wgsl','shaders/world_light.wgsl','textures/terrain/diffuse.ktx2'];
    const starter=['height.bin','layers.l2t','weights.ktx2'].map(f=>terrain+f);
    starter.push("world/environment/lights.l2e","world/environment/sky.ktx2");
    const streaming=['0_0.l2c','0_0_lod3.l2c','manifest.json'].map(f=>terrain+'chunks/'+f);
    for(const name of [...core,...starter.slice(1),...streaming]){
      const target=path.join(root,'assets',name);
      await fs.mkdir(path.dirname(target),{recursive:true});
      await fs.writeFile(target,name);
    }
    const output=path.join(root,'assets/distribution');
    // This fixture exercises the unsigned local publisher. Never inherit a machine's signing key.
    const env={...process.env};
    delete env.L2_RELEASE_SIGNING_KEY;
    delete env.L2_RELEASE_SEQUENCE;
    delete env.L2_KTX_CLI;
    async function publish(value){
      await fs.writeFile(source,value);
      await promisify(execFile)(process.execPath,[path.join(root,'scripts/publish-assets.mjs'),'--release'],{env});
      const release=JSON.parse(await fs.readFile(path.join(output,'release.json'),'utf8'));
      await openRelease({includePrevious:true,fetcher:async()=>new Response(JSON.stringify(release))});
      assert.equal(await fs.readFile(source,'utf8'),value);
      return release;
    }
    const a=await publish('A'),b=await publish('B'),repeat=await publish('B'),c=await publish('C');
    assert.equal(a.previous,undefined);
    assert.equal(a.files[2].name,'snippets/example/inline0.js');
    assert.equal(b.previous.releaseVersion,a.releaseVersion);
    assert.deepEqual(repeat,b);
    assert.equal(c.previous.releaseVersion,b.releaseVersion);
    assert.equal(c.previous.previous,undefined);
    for(const release of [a,b,c]){
      assert.deepEqual(release.manifest.assets.map(a=>a.path),[...core,...starter,...streaming].sort());
      assert.deepEqual(release.manifest.packages.map(p=>[p.required,p.paths]),[[true,core],[true,starter.slice().sort()],[false,streaming]]);
      const asset=release.manifest.assets.find(a=>a.path===terrain+'height.bin');
      assert.equal(await sha256(await fs.readFile(path.join(output,'blobs',asset.sha256.slice(0,2),asset.sha256))),asset.sha256);
      for(const file of release.files) assert.equal(await sha256(await fs.readFile(path.join(output,'releases',release.releaseVersion,file.name))),file.sha256);
    }
    const verify=()=>promisify(execFile)(path.join(root,'.local/editor-tools/l2-build.exe'),["verify","release"],{cwd:root});
    const pointer=path.join(output,"manifest.json");
    const originalPointer=await fs.readFile(pointer);
    const changed=JSON.parse(originalPointer);
    changed.packages[1].required=false;
    await fs.writeFile(pointer,JSON.stringify(changed));
    await assert.rejects(verify(),/Manifest mismatch/);
    await fs.writeFile(pointer,originalPointer);
    const row=c.manifest.assets.find(a=>a.path===terrain+"height.bin");
    const broken=path.join(output,"blobs",row.sha256.slice(0,2),row.sha256);
    await fs.writeFile(broken,"X");
    await assert.rejects(verify(),/Damaged asset/);
    assert.deepEqual(await publish("C"),c);
    await verify();
    const engine=path.join(output,"releases",c.releaseVersion,"l2_bevy_bg.wasm");
    await fs.writeFile(engine,"bad");
    await assert.rejects(verify(),/Damaged engine file/);
    assert.deepEqual(await publish("C"),c);
    await verify();
    const bsp="world/regions/17_22/bsp/scene.l2b";
    const shader="shaders/bsp_split.wgsl";
    const file=path.join(root,"assets",bsp);
    await fs.mkdir(path.dirname(file),{recursive:true});
    await fs.writeFile(file,"prepared");
    await fs.writeFile(file+".tmp","private");
    await fs.writeFile(path.join(path.dirname(file),"draft.json"),"private");
    const lampPath="world/environment/lights.l2e";
    for(const module of ["scripts/light-store.mjs","web/light-model.mjs"])
      await fs.copyFile(new URL("../"+module,import.meta.url),path.join(root,module));
    const {lightStore}=await import("./light-store.mjs");
    const original=Buffer.alloc(36);
    original.write("L2E1");original.writeUInt32LE(1,4);
    original.writeFloatLE(12,20);
    await fs.writeFile(path.join(root,"assets",lampPath),original);
    const lights=lightStore(root);
    lights.save({revision:lights.load().revision,changes:{0:{x:-3.5,radius:24}}});
    const d=await publish("D");
    const entry=d.manifest.assets.find(a=>a.path===lampPath);
    const blob=await fs.readFile(path.join(output,"blobs",entry.sha256.slice(0,2),entry.sha256));
    assert.equal(blob.readFloatLE(8),-3.5);
    assert.equal(blob.readFloatLE(20),24);
    assert.deepEqual(await fs.readFile(path.join(root,"assets",lampPath)),original);
    assert.deepEqual(d.manifest.assets.map(a=>a.path),[...core,...starter,...streaming,bsp,shader].sort());
    assert.ok(d.manifest.packages[0].paths.includes(shader));
    assert.ok(d.manifest.packages[1].paths.includes(bsp));
  } finally {await fs.rm(root,{recursive:true,force:true});}
});

import {createTransferGate} from '../web/launcher-transfer.mjs';
test('launcher gate requires manual start and resumes all waiting consumers',async()=>{
  const gate=createTransferGate();
  let count=0;
  const jobs=Array.from({length:4},async()=>{await gate.wait();count++;});
  await Promise.resolve();
  assert.equal(count,0);
  gate.resume();
  await Promise.all(jobs);
  assert.equal(count,4);
  gate.pause();
  const next=gate.wait().then(()=>count++);
  await Promise.resolve();
  assert.equal(count,4);
  gate.resume();
  await next;
  assert.equal(count,5);
});
test('launcher gate respects immediate pause after resume',async()=>{
  const gate=createTransferGate();
  let passed=false;
  const job=gate.wait().then(()=>{passed=true;});
  gate.resume();
  gate.pause();
  await Promise.resolve();
  await Promise.resolve();
  assert.equal(passed,false);
  gate.resume();
  await job;
  assert.equal(passed,true);
});

import {locateStatic,resolveStatic} from './static-security.mjs';
test('static server rejects unsafe paths and preserves valid asset URLs',async()=>{
  const p=await import('node:path');
  const root=p.resolve('web'),assets=p.resolve('assets');
  assert.equal(locateStatic('/',root,assets).file,p.join(root,'index.html'));
  assert.equal(locateStatic('/assets/world/a.bin?v=1',root,assets).file,p.join(assets,'world/a.bin'));
  for(const url of ['/../secret','/%2e%2e/secret','/.env','/assets/.git/config','/a%5cb','/a%00b','/a:b','/a%20','/a.']) assert.equal(locateStatic(url,root,assets),null,url);
  assert.throws(()=>locateStatic('/%zz',root,assets));
});
test('static server rejects symlink escaping public root',async()=>{
  const fs=await import('node:fs/promises'),p=await import('node:path'),os=await import('node:os');
  const tmp=await fs.mkdtemp(p.join(os.tmpdir(),'l2-security-'));
  try{
    const root=p.join(tmp,'web');await fs.mkdir(root);
    const secret=p.join(tmp,'secret');await fs.writeFile(secret,'fixture');
    await fs.symlink(secret,p.join(root,'link'));
    assert.equal(await resolveStatic(locateStatic('/link',root,root)),null);
    await fs.writeFile(p.join(root,'index.html'),'fixture');
    assert.equal(await resolveStatic(locateStatic('/',root,root)),await fs.realpath(p.join(root,'index.html')));
  }finally{await fs.rm(tmp,{recursive:true,force:true});}
});

test('static server denies common secret and debug file types',()=>{
  for(const url of ['/certificate.key','/assets/backup.SQL','/pkg/client.js.map','/secrets/config.json','/assets/release.tmp','/credentials/token.json']) assert.equal(locateStatic(url,'web','assets'),null,url);
  assert.ok(locateStatic('/assets/world/height.bin','web','assets'));
  assert.ok(locateStatic('/pkg/l2_bevy.js','web','assets'));
});

import {signRelease} from './release-signature.mjs';
import {verifySignedRelease} from '../web/release-signature.mjs';
test('Ed25519 release signature rejects tampering and wrong trust key',async()=>{
  const {generateKeyPairSync}=await import('node:crypto');
  const pair=generateKeyPairSync('ed25519'),other=generateKeyPairSync('ed25519');
  const pem=pair.privateKey.export({type:'pkcs8',format:'pem'});
  const pub=pair.publicKey.export({type:'spki',format:'der'});
  const descriptor={schema:2,releaseVersion:'fixture',manifest:{assets:[]}};
  const envelope=signRelease(descriptor,pem);
  assert.deepEqual(await verifySignedRelease(envelope,pub),descriptor);
  await assert.rejects(verifySignedRelease({...envelope,payload:envelope.payload.replace('fixture','modified')},pub),/signature mismatch/);
  await assert.rejects(verifySignedRelease(envelope,other.publicKey.export({type:'spki',format:'der'})),/signature mismatch/);
  await assert.rejects(verifySignedRelease(envelope,null),/trust key/);
  await assert.rejects(verifySignedRelease({...envelope,signature:'00'},pub),/Invalid/);
});

test('signed discovery never falls back to unsigned release',async()=>{
  const {generateKeyPairSync}=await import('node:crypto');
  const pair=generateKeyPairSync('ed25519');
  const publicKey=pair.publicKey.export({type:'spki',format:'der'});
  const snapshot=await manifest([record]);
  const contentVersion=snapshot.contentVersion;
  const files=['l2_bevy.js','l2_bevy_bg.wasm'].map(name=>({name,bytes:5,sha256:record.sha256}));
  const releaseVersion=await sha256(new TextEncoder().encode(JSON.stringify({contentVersion,files})));
  const descriptor={schema:2,contentVersion,releaseVersion,files,manifest:snapshot,sequence:1,issuedAt:Date.now(),expiresAt:Date.now()+60000};
  const rollbackOptions={storage:{getItem:()=>null,setItem:()=>{}},locks:{request:async(n,o,fn)=>fn()}};
  let value=signRelease(descriptor,pair.privateKey.export({type:'pkcs8',format:'pem'})),calls=0;
  const fetcher=async url=>{calls++;assert.ok(url.endsWith('/release.signed.json'));return new Response(JSON.stringify(value));};
  assert.equal((await openRelease({publicKey,fetcher,rollbackOptions})).manifest.contentVersion,contentVersion);
  value=descriptor;
  await assert.rejects(openRelease({publicKey,fetcher,rollbackOptions}),/Invalid signed/);
  assert.equal(calls,2);
  await assert.rejects(openRelease({requireSignature:true,fetcher:async()=>new Response('',{status:404})}));
});

test('local key generator refuses project paths and existing private keys',async()=>{
  const root=await fs.mkdtemp(path.join(tmpdir(),'l2-key-test-'));
  try{
    const project=path.join(root,'project'),scripts=path.join(project,'scripts'),external=path.join(root,'keys');
    await fs.mkdir(scripts,{recursive:true});
    for(const name of ['generate-release-key.mjs','static-security.mjs']) await fs.copyFile(new URL('./'+name,import.meta.url),path.join(scripts,name));
    const run=dir=>promisify(execFile)(process.execPath,[path.join(scripts,'generate-release-key.mjs'),dir]);
    await assert.rejects(run(path.join(project,'web','keys')));
    await run(external);
    const privateFile=path.join(external,'release-private.pem');
    const before=await fs.readFile(privateFile);
    const publicKey=await fs.readFile(path.join(external,'release-public.der'));
    assert.deepEqual(await verifySignedRelease(signRelease({fixture:true},before),publicKey),{fixture:true});
    await assert.rejects(run(external));
    assert.deepEqual(await fs.readFile(privateFile),before);
  }finally{await fs.rm(root,{recursive:true,force:true});}
});

import {validateReleaseFreshness,rememberRelease} from '../web/release-freshness.mjs';
test('signed freshness rejects expired releases and rollback across discoveries',async()=>{
  const now=1000000,release={sequence:2,issuedAt:now-100,expiresAt:now+100,releaseVersion:'a'};
  validateReleaseFreshness(release,{now});
  assert.throws(()=>validateReleaseFreshness(release,{now:now+100}),/expired/);
  assert.throws(()=>validateReleaseFreshness({...release,sequence:0},{now}),/metadata/);
  let value=null;
  const options={storage:{getItem:()=>value,setItem:(k,v)=>{value=v;}},locks:{request:async(n,o,fn)=>fn()}};
  await rememberRelease(release,options);
  await rememberRelease(release,options);
  await assert.rejects(rememberRelease({...release,sequence:1},options),/rollback/);
  await assert.rejects(rememberRelease({...release,releaseVersion:'b'},options),/rollback/);
  await rememberRelease({...release,sequence:3,releaseVersion:'b'},options);
});

import {moduleIntegrity} from '../web/release-module-integrity.mjs';
test('module integrity maps engine and snippets to exact hierarchical URLs',()=>{
  const digest='ab'.repeat(32),base='https://example.test/assets/distribution/releases/fixture/';
  const files=['l2_bevy.js','l2_bevy_bg.wasm','snippets/example/inline0.js'].map(name=>({name,sha256:digest}));
  const sri='sha256-'+Buffer.from(digest,'hex').toString('base64');
  assert.deepEqual(moduleIntegrity(files,base+'l2_bevy.js',base),{[base+'l2_bevy.js']:sri,[base+'snippets/example/inline0.js']:sri});
  assert.throws(()=>moduleIntegrity(files.slice(1),base+'l2_bevy.js',base),/Missing engine/);
});

import {startupPolicy} from '../web/startup-policy.mjs';
test('production startup cannot be downgraded by URL parameters',()=>{
  const key=new Uint8Array([1]);
  for(const query of ['', '?launcher=0&release=0','?asset-cache=1','?editor=1']){
    assert.deepEqual(startupPolicy(query,key,true),{launcher:true,release:true,cache:false,editor:false});
    assert.deepEqual(startupPolicy(query,key,false),{launcher:true,release:true,cache:false,editor:true});
  }
  assert.throws(()=>startupPolicy('',null,true),/trust key missing/);
  assert.deepEqual(startupPolicy('',null),{launcher:false,release:false,cache:false,editor:true});
  assert.deepEqual(startupPolicy('?launcher=1&release=1',null),{launcher:true,release:true,cache:false,editor:true});
  assert.deepEqual(startupPolicy('?asset-cache=1',null),{launcher:false,release:false,cache:true,editor:true});
});

import {productionPath} from './production-policy.mjs';
test('production allowlist excludes development and raw assets',()=>{
  const hash='ab'.repeat(32),base='/assets/distribution/';
  for(const url of ['/editor.mjs','/pkg/l2_bevy.js','/assets/world/height.bin',base+'release.json',base+'manifest.json','/.env','/scripts/serve.mjs',base+'blobs/ff/'+hash,base+'releases/'+hash+'/snippets/../secret.js']) assert.equal(productionPath(url),null,url);
  assert.equal(productionPath('/'),'index.html');
  for(const url of ['/bootstrap.mjs',base+'release.signed.json',base+'blobs/ab/'+hash,base+'releases/'+hash+'/l2_bevy.js',base+'releases/'+hash+'/snippets/example/inline0.js']) assert.equal(productionPath(url),url.slice(1));
});
