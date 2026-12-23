import test from 'node:test';
import assert from 'node:assert/strict';
import fs from 'node:fs/promises';
import os from 'node:os';
import path from 'node:path';
import {fileURLToPath} from 'node:url';
import {generateKeyPairSync,sign,verify,createHash} from 'node:crypto';
import {spawnSync} from 'node:child_process';
const scripts=path.dirname(fileURLToPath(import.meta.url));
test('production preflight rejects invalid engine without changing existing distribution',async()=>{
 const base=await fs.mkdtemp(path.join(os.tmpdir(),'l2-preflight-'));
 try{
  const project=path.join(base,'project'),pkg=path.join(project,'target/release-web/pkg'),out=path.join(project,'target/release-web/distribution');
  for(const dir of [pkg,out,path.join(project,'assets'),path.join(project,'scripts')])await fs.mkdir(dir,{recursive:true});
  await fs.mkdir(path.join(project,'.local/editor-tools'),{recursive:true});
  await fs.copyFile(new URL('../.local/editor-tools/l2-build.exe',import.meta.url),path.join(project,'.local/editor-tools/l2-build.exe'));
  const {privateKey,publicKey}=generateKeyPairSync('ed25519'),key=path.join(base,'key.pem');
  await fs.writeFile(key,privateKey.export({format:'pem',type:'pkcs8'}));
  const payload=JSON.stringify({sequence:1});
  const envelope=JSON.stringify({schema:1,payload,signature:sign(null,Buffer.from(payload),privateKey).toString('hex')});
  await fs.writeFile(path.join(out,'release.signed.json'),envelope);
  await fs.writeFile(path.join(out,'manifest.json'),'previous manifest');
  await fs.writeFile(path.join(project,'assets','manifest.json'),'{}');
  const wasm=path.join(pkg,'l2_bevy_bg.wasm'),js=path.join(pkg,'l2_bevy.js');
  const header=Buffer.from([0,97,115,109,1,0,0,0]);
  async function reject(pattern,late=false){
   const run=spawnSync(path.join(project,'.local/editor-tools/l2-build.exe'),['publish','production'],{cwd:project,env:{...process.env,L2_RELEASE_SIGNING_KEY:key,L2_RELEASE_SEQUENCE:'2'},encoding:'utf8'});
   assert.notEqual(run.status,0);
   assert.match(run.stderr,pattern);
   assert.equal(await fs.readFile(path.join(out,'release.signed.json'),'utf8'),envelope);
   assert.equal(await fs.readFile(path.join(out,'manifest.json'),'utf8'),'previous manifest');
   if(!late)assert.deepEqual((await fs.readdir(out)).sort(),['manifest.json','release.signed.json']);
   await assert.rejects(fs.access(path.join(out,'release.json')),{code:'ENOENT'});
  }
  const lock=path.join(path.dirname(out),'.publish.lock');
  await fs.writeFile(lock,'existing publisher');
  await reject(/EEXIST/);
  assert.equal(await fs.readFile(lock,'utf8'),'existing publisher');
  await fs.unlink(lock);
  await fs.writeFile(wasm,Buffer.from([0]));
  await reject(/Invalid WASM/);
  await assert.rejects(fs.access(lock),{code:'ENOENT'});
  await fs.writeFile(wasm,Buffer.concat([header,Buffer.from([0,5,4]),Buffer.from('name')]));
  await reject(/Production WASM audit failed/);
  await fs.writeFile(wasm,header);
  await reject(/ENOENT/);
  await fs.writeFile(js,'export {};');
  await fs.mkdir(path.join(pkg,'snippets'));
  await fs.writeFile(path.join(pkg,'snippets','debug.js.map'),'{}');
  await reject(/Unexpected production engine file/);
  await fs.rm(path.join(pkg,'snippets','debug.js.map'));
  if(process.platform!=='win32'){
   const external=path.join(base,'external.js');
   await fs.writeFile(external,'export {};');
   const linked=path.join(pkg,'snippets','linked.js');
   await fs.symlink(external,linked);
   await reject(/Unexpected symlink/);
   await fs.rm(linked);
   await fs.rm(path.join(pkg,'snippets'),{recursive:true});
   await fs.symlink(base,path.join(pkg,'snippets'),'dir');
   await reject(/Invalid snippets directory/);
   await fs.rm(path.join(pkg,'snippets'));
   await fs.rm(js);
   await fs.symlink(external,js);
   await reject(/Unexpected production engine link/);
   await fs.unlink(js);
   await fs.writeFile(js,'export {};');
  }
  // Valid engine reaches late bootstrap preparation, but index.html is absent.
  await reject(/ENOENT.*index\.html/,true);
  await assert.rejects(fs.access(lock),{code:'ENOENT'});
  assert.ok((await fs.readdir(out)).includes('releases'));
  const {productionBootstrapFiles}=await import('./production-policy.mjs');
  await fs.mkdir(path.join(project,'web'));
  for(const name of productionBootstrapFiles)await fs.writeFile(path.join(project,'web',name),'fixture');
  function publish(sequence,extra=[]){
   return spawnSync(path.join(project,'.local/editor-tools/l2-build.exe'),['publish','production',...extra],{cwd:project,env:{...process.env,L2_RELEASE_SIGNING_KEY:key,L2_RELEASE_SEQUENCE:String(sequence)},encoding:'utf8'});
  }
  const success=publish(2);
  assert.equal(success.status,0,success.stderr);
  const signed=await fs.readFile(path.join(out,'release.signed.json'),'utf8');
  const next=JSON.parse(signed),descriptor=JSON.parse(next.payload);
  assert.equal(descriptor.sequence,2);
  assert.ok(verify(null,Buffer.from(next.payload),publicKey,Buffer.from(next.signature,'hex')));
  const manifest=await fs.readFile(path.join(out,'manifest.json'),'utf8');
  assert.deepEqual(JSON.parse(manifest),descriptor.manifest);
  const release=await fs.readFile(path.join(out,'release.json'),'utf8');
  for(const sequence of [1,2]){
   const rejected=publish(sequence);
   assert.notEqual(rejected.status,0);
   assert.match(rejected.stderr,/Production sequence must increase/);
   assert.equal(await fs.readFile(path.join(out,'release.signed.json'),'utf8'),signed);
   assert.equal(await fs.readFile(path.join(out,'manifest.json'),'utf8'),manifest);
   assert.equal(await fs.readFile(path.join(out,'release.json'),'utf8'),release);
  }
  // Exercise the real pack compiler and index validator against the fixture assets.
  for(const name of ['asset-manifest.mjs','l2pack.mjs','l2pack-index.mjs'])
   await fs.copyFile(path.join(scripts,'../web',name),path.join(project,'web',name));
  await fs.writeFile(path.join(project,'web','l2pack-fetch.mjs'),'fixture');
  await fs.writeFile(path.join(project,'assets','manifest.json'),'{"changed":true}');
  const packed=publish(3,['--l2pack']);
  assert.equal(packed.status,0,packed.stderr);
  const packEnvelope=JSON.parse(await fs.readFile(path.join(out,'release.signed.json'),'utf8'));
  assert.ok(verify(null,Buffer.from(packEnvelope.payload),publicKey,Buffer.from(packEnvelope.signature,'hex')));
  const packRelease=JSON.parse(packEnvelope.payload);
  assert.equal(packRelease.sequence,3);
  assert.notEqual(packRelease.contentVersion,descriptor.contentVersion);
  assert.ok(packRelease.transport.packs.length>0);
  for(const pack of packRelease.transport.packs){
   const bytes=await fs.readFile(path.join(out,'packs',pack.sha256+'.l2pack'));
   assert.equal(bytes.length,pack.bytes);
   assert.equal(createHash('sha256').update(bytes).digest('hex'),pack.sha256);
  }
  assert.deepEqual(JSON.parse(await fs.readFile(path.join(out,'manifest.json'),'utf8')),packRelease.manifest);
  await assert.rejects(fs.access(lock),{code:'ENOENT'});
 }finally{await fs.rm(base,{recursive:true,force:true});}
});

test('production route policy rejects malformed and private paths',async()=>{
 const {productionPath}=await import('./production-policy.mjs');
 const prefix='/assets/distribution/releases/'+'a'.repeat(64)+'/';
 for(const url of ['/%','/%FF','/index.html%00','/index.html%0a','/../index.html','/%2e%2e/index.html','/scripts/publish-assets.mjs','/assets/distribution/manifest.json',prefix+'snippets/debug.js.map',prefix+'snippets/%2e%2e/l2_bevy.js',prefix+'snippets/a%5cb.js'])assert.equal(productionPath(url),null,url);
 assert.equal(productionPath('/'),'index.html');
 assert.equal(productionPath('/index.html?v=1'),'index.html');
 assert.equal(productionPath(prefix+'snippets/a.js'),prefix.slice(1)+'snippets/a.js');
});

test("preview verifies static assets and keeps the last release on a failed stream",async t=>{
  const project=await fs.mkdtemp(path.join(os.tmpdir(),"l2-preview-"));
  t.after(()=>fs.rm(project,{recursive:true,force:true,maxRetries:3}));
  for(const name of ["assets/shaders","content/Maps","scripts","target/release-web/pkg",".local/editor-tools"])
    await fs.mkdir(path.join(project,name),{recursive:true});
  const exe=path.join(project,".local/editor-tools/l2-build.exe");
  await fs.copyFile(path.join(scripts,"../.local/editor-tools/l2-build.exe"),exe);
  const put=(file,data)=>fs.writeFile(path.join(project,file),data);
  await put("content/Maps/placements.json","{}");
  await put("assets/shaders/bsp_split.wgsl","shader");
  await put("target/release-web/pkg/l2_bevy.js","export {}");
  await put("target/release-web/pkg/l2_bevy_bg.wasm","fixture");
  const publish=()=>spawnSync(exe,["publish","preview"],
    {cwd:project,encoding:"utf8",windowsHide:true});
  const frame=b=>{
    const bytes=Buffer.from(b),size=Buffer.alloc(4);
    size.writeUInt32LE(bytes.length);
    return Buffer.concat([size,bytes]);
  };
  const stream=rows=>spawnSync(exe,["publish-stream","preview"],{
    cwd:project,encoding:"utf8",windowsHide:true,
    input:Buffer.concat([frame(JSON.stringify(files)),...rows.flatMap(([n,b])=>[frame(n),frame(b)]),frame("")])
  });
  const files=await Promise.all(["l2_bevy.js","l2_bevy_bg.wasm"].map(async name=>{
    const data=await fs.readFile(path.join(project,"target/release-web/pkg",name));
    return {name,bytes:data.length,sha256:createHash("sha256").update(data).digest("hex")};
  }));
  const model="world/meshes/0123456789abcdef.l2s";
  const result=stream([["shaders/bsp_split.wgsl","shader"],["world/static.l2s","index"],[model,"mesh"]]);
  assert.equal(result.status,0,result.stderr);
  const output=path.join(project,"target/release-preview/distribution");
  const {manifest:doc,releaseVersion}=JSON.parse(result.stdout);
  await fs.writeFile(path.join(output,"manifest.json"),JSON.stringify(doc));
  await fs.writeFile(path.join(output,"release.json"),JSON.stringify({schema:2,contentVersion:doc.contentVersion,files,manifest:doc,releaseVersion}));
  const release=await fs.readFile(path.join(output,"release.json"),"utf8");
  const manifest=await fs.readFile(path.join(output,"manifest.json"),"utf8");
  assert.deepEqual(JSON.parse(manifest).packages.map(p=>p.paths),[["shaders/bsp_split.wgsl"],["world/static.l2s"],[model]]);
  const check=spawnSync(exe,["verify","preview"],{cwd:project,encoding:"utf8",windowsHide:true});
  assert.equal(check.status,0,check.stderr);
  for(const name of ["../private","textures/draft.ktx2",model]){
    assert.notEqual(stream([["shaders/bsp_split.wgsl","shader"],[model,"new"],[name,"bad"]]).status,0);
    // The missing compiler must also leave the previous publication intact.
    assert.notEqual(publish().status,0);
    assert.equal(await fs.readFile(path.join(output,"release.json"),"utf8"),release);
    assert.equal(await fs.readFile(path.join(output,"manifest.json"),"utf8"),manifest);
  }
});

test("native preview publishes and verifies without Node or the legacy scripts",async t=>{
  const project=await fs.mkdtemp(path.join(os.tmpdir(),"l2-preview-native-"));
  t.after(()=>fs.rm(project,{recursive:true,force:true,maxRetries:3}));
  const exe=path.join(scripts,"../.local/editor-tools/l2-build.exe");
  const pkg=path.join(project,"target/release-web/pkg");
  const terrain=path.join(project,"assets/world/regions/17_22/terrain");
  const output=path.join(project,"target/release-preview/distribution");
  for(const dir of [pkg,terrain]) await fs.mkdir(dir,{recursive:true});
  await fs.writeFile(path.join(terrain,"height.bin"),"terrain");
  await fs.writeFile(path.join(pkg,"l2_bevy.js"),"export {}");
  await fs.writeFile(path.join(pkg,"l2_bevy_bg.wasm"),Buffer.from([0,97,115,109,1,0,0,0]));
  const env=Object.fromEntries(Object.entries(process.env).filter(([key])=>key.toUpperCase()!=="PATH"));
  env.PATH=path.join(project,"empty");
  env.L2_RELEASE_SIGNING_KEY=path.join(project,"unused.pem");
  for(const command of ["publish","verify"]){
    const result=spawnSync(exe,[command,"preview"],{cwd:project,env,encoding:"utf8",windowsHide:true});
    assert.equal(result.status,0,result.stderr);
  }
  const doc=JSON.parse(await fs.readFile(path.join(output,"release.json"),"utf8"));
  assert.deepEqual(doc.manifest.assets.map(a=>a.path),["world/regions/17_22/terrain/height.bin"]);
  await assert.rejects(fs.access(path.join(output,"release.signed.json")),{code:"ENOENT"});
});
