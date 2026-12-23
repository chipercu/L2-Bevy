import {sha256} from '../web/asset-manifest.mjs';
import test from 'node:test';
import assert from 'node:assert/strict';
import {openRelease} from '../web/client-release.mjs';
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
      await promisify(execFile)(path.join(root,'.local/editor-tools/l2-build.exe'),['publish','release'],{env,cwd:root});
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

import {sign} from 'node:crypto';
// Independent input for the browser verifier.
function signRelease(value,key){
  const payload=JSON.stringify(value);
  return {schema:1,payload,signature:sign(null,Buffer.from(payload),key).toString('hex')};
}
import {verifySignedRelease} from '../web/release-signature.mjs';
test('local key generator refuses project paths and existing private keys',async()=>{
  const root=await fs.mkdtemp(path.join(tmpdir(),'l2-key-test-'));
  try{
    const project=path.join(root,'project'),scripts=path.join(project,'scripts'),external=path.join(root,'keys');
    await fs.mkdir(scripts,{recursive:true});
    const run=dir=>promisify(execFile)(path.resolve('.local/editor-tools/l2-build.exe'),['keygen',dir],{cwd:project});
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
