import {openRelease} from '../web/client-release.mjs';
import {get as httpGet} from 'node:http';
import test from 'node:test';
import assert from 'node:assert/strict';
import fs from 'node:fs/promises';
import os from 'node:os';
import path from 'node:path';
import {spawn} from 'node:child_process';
import {once} from 'node:events';
import {fileURLToPath} from 'node:url';
const script=fileURLToPath(new URL('../.local/editor-tools/l2-build.exe',import.meta.url));
test('production HTTP boundary',async()=>{
  const root=await fs.mkdtemp(path.join(os.tmpdir(),'l2-prod-'));
  const state=await fs.mkdtemp(path.join(os.tmpdir(),'l2-state-'));
  const next=await fs.mkdtemp(path.join(os.tmpdir(),'l2-next-'));
  let child;
  try{
    await fs.mkdir(path.join(root,'assets/distribution'),{recursive:true});
    const digest=bytes=>createHash('sha256').update(bytes).digest('hex');
    const asset=Buffer.from('terrain');
    const assets=[{path:'world/height.bin',bytes:asset.length,sha256:digest(asset)}];
    const contentVersion=digest(JSON.stringify(assets));
    const manifest={schema:1,contentVersion,assets};
    const engine=[Buffer.from('export default 0'),Buffer.from([0,97,115,109])];
    const files=['l2_bevy.js','l2_bevy_bg.wasm'].map((name,i)=>({name,bytes:engine[i].length,sha256:digest(engine[i])}));
    const releaseVersion=digest(JSON.stringify({contentVersion,files}));
    const blob=path.join(root,'assets/distribution/blobs',assets[0].sha256.slice(0,2),assets[0].sha256);
    await fs.mkdir(path.dirname(blob),{recursive:true});
    await fs.writeFile(blob,asset);
    const engineDir=path.join(root,'assets/distribution/releases',releaseVersion);
    await fs.mkdir(engineDir,{recursive:true});
    for(let i=0;i<files.length;i++) await fs.writeFile(path.join(engineDir,files[i].name),engine[i]);
    const {privateKey,publicKey}=generateKeyPairSync('ed25519');
    const keyPath=path.join(root,'test-public.der');
    await fs.writeFile(keyPath,publicKey.export({format:'der',type:'spki'}));
    const descriptor=path.join(root,'assets/distribution/release.signed.json');
    const now=Date.now();
    const envelopeFor=metadata=>{
      const payload=JSON.stringify(metadata);
      return {schema:1,payload,signature:sign(null,Buffer.from(payload),privateKey).toString('hex')};
    };
    const htmlTemplate='production<script type="module" src="./bootstrap.mjs"></script>';
    const bootstrap=[];
    for(const name of productionBootstrapFiles){
      const bytes=name==='release-trust.mjs'?productionTrustBytes(publicKey.export({format:'der',type:'spki'})):Buffer.from(name==='index.html'?htmlTemplate:'fixture '+name);
      await fs.writeFile(path.join(root,name),bytes);
      bootstrap.push({name,bytes:bytes.length,sha256:digest(bytes)});
    }
    const envelope=envelopeFor({bootstrap,schema:2,manifest,contentVersion,files,releaseVersion,sequence:1,issuedAt:now,expiresAt:now+60000});
    await fs.writeFile(descriptor,JSON.stringify(envelope));
    const descriptorUrl='https://example.invalid/client/1/assets/distribution/release.signed.json';
    let writes=0;
    const options={
      publicKey:publicKey.export({format:'der',type:'spki'}),
      descriptorUrl,
      fetcher:async url=>{
        assert.equal(String(url),descriptorUrl);
        return new Response(JSON.stringify(envelope),{headers:{'Content-Type':'application/json'}});
      },
      rollbackOptions:{
        storage:{getItem:()=>null,setItem:()=>{writes++;}},
        locks:{request:async(_name,_options,callback)=>callback()}
      }
    };
    await assert.rejects(openRelease({...options,expectedSequence:2}),/Signed release sequence mismatch/);
    assert.equal(writes,0);
    const opened=await openRelease({...options,expectedSequence:1});
    assert.equal(opened.engineUrl,'/assets/distribution/releases/'+releaseVersion+'/l2_bevy.js');
    assert.equal(writes,1);
    const pointer=path.join(state,'active.json');
    const active={schema:1,sequence:1,releaseVersion,stage:await fs.realpath(root)};
    await fs.writeFile(pointer,JSON.stringify(active));
    const launch=()=>spawn(script,['serve',state,keyPath],{env:{...process.env,L2_PRODUCTION_PORT:'0',},stdio:['ignore','pipe','pipe']});
    child=launch();
    assert.notEqual((await once(child,'exit'))[0],0);
    await fs.writeFile(path.join(root,'.production-ready'),JSON.stringify({schema:1,releaseVersion}));
    for(const invalid of [
      {...envelope,signature:'00'.repeat(64)},
      envelopeFor({releaseVersion,sequence:1,issuedAt:now-60000,expiresAt:now-1})
    ]){
      await fs.writeFile(descriptor,JSON.stringify(invalid));
      child=launch();
      assert.notEqual((await once(child,'exit'))[0],0);
    }
    const trustPath=path.join(root,'release-trust.mjs');
    const trustOriginal=await fs.readFile(trustPath);
    const wrongTrust=productionTrustBytes(generateKeyPairSync('ed25519').publicKey.export({format:'der',type:'spki'}));
    await fs.writeFile(trustPath,wrongTrust);
    await fs.writeFile(descriptor,JSON.stringify(envelopeFor({...JSON.parse(envelope.payload),bootstrap:bootstrap.map(r=>r.name==='release-trust.mjs'?{name:r.name,bytes:wrongTrust.length,sha256:digest(wrongTrust)}:r)})));
    await assert.rejects(exec(script,['serve',state,keyPath],{timeout:10000}),/Production bootstrap trust key mismatch/);
    await fs.writeFile(trustPath,trustOriginal);
    await fs.writeFile(descriptor,JSON.stringify(envelope));
    for(const invalid of [{...active,sequence:2},{...active,releaseVersion:'cd'.repeat(32)},{...active,schema:2}]){
      await fs.writeFile(pointer,JSON.stringify(invalid));
      child=launch();
      assert.notEqual((await once(child,'exit'))[0],0);
    }
    await fs.writeFile(pointer,JSON.stringify(active));
    await fs.writeFile(blob,Buffer.alloc(asset.length));
    child=launch();
    assert.notEqual((await once(child,'exit'))[0],0);
    await fs.writeFile(blob,asset);
    await fs.rm(path.join(engineDir,files[1].name));
    child=launch();
    assert.notEqual((await once(child,'exit'))[0],0);
    await fs.writeFile(path.join(engineDir,files[1].name),engine[1]);
    await fs.writeFile(path.join(root,'index.html'),htmlTemplate);
    await fs.writeFile(path.join(root,'editor.mjs'),'private editor');
    await fs.rm(path.join(root,'bootstrap.mjs'));
    await fs.symlink(path.join(root,'editor.mjs'),path.join(root,'bootstrap.mjs'));
    child=launch();
    assert.notEqual((await once(child,'exit'))[0],0);
    await fs.rm(path.join(root,'bootstrap.mjs'));
    await fs.writeFile(path.join(root,'bootstrap.mjs'),'fixture bootstrap.mjs');
    await fs.writeFile(path.join(root,'index.html'),'corruption');
    child=launch();
    assert.notEqual((await once(child,'exit'))[0],0);
    await fs.writeFile(path.join(root,'index.html'),htmlTemplate);
    child=launch();
    const port=await new Promise((resolve,reject)=>{
      let output='';
      child.stdout.on('data',chunk=>{output+=chunk;const match=output.match(/127\.0\.0\.1:(\d+)/);if(match)resolve(match[1]);});
      child.once('exit',code=>reject(Error('Server exited '+code)));
      child.once('error',reject);
    });
    const health=sequence=>exec(script,['health',String(sequence)],{env:{...process.env,L2_PRODUCTION_PORT:String(port)}});
    await health(1);
    await assert.rejects(health(2),/Unhealthy release/);
    const base='http://127.0.0.1:'+port;
    const navigation=await new Promise((resolve,reject)=>{
      httpGet(base+'/?test=1',{headers:{'Sec-Fetch-Mode':'navigate'}},res=>{res.resume();resolve(res);}).on('error',reject);
    });
    assert.equal(navigation.statusCode,302);
    assert.equal(navigation.headers.location,'/client/1/index.html?test=1');
    const response=await fetch(base);
    assert.equal(response.status,200);
    assert.equal(response.headers.get('x-l2-release-sequence'),'1');
    const identity=digest(JSON.stringify([await fs.realpath(state),(await fs.readFile(keyPath)).toString('hex')]));
    assert.equal(response.headers.get('x-l2-backend-identity'),identity);
    await assert.rejects(exec(script,['serve',state,keyPath],{env:{...process.env,L2_BACKEND_OWNER_PID:'0'},timeout:10000}),/Invalid backend owner PID/);
    await assert.rejects(exec(script,['serve',state,keyPath],{env:{...process.env,L2_PRODUCTION_PORT:port,L2_BACKEND_OWNER_PID:String(process.pid)},timeout:10000}),/Production port already occupied/);
    assert.equal((await fetch(base,{method:'HEAD'})).headers.get('x-l2-backend-identity'),identity);

    assert.equal((await fetch(base,{headers:{'X-L2-Expected-Sequence':'1'}})).status,200);
    assert.equal((await fetch(base,{headers:{'X-L2-Expected-Sequence':'2'}})).status,409);
    assert.equal((await fetch(base,{headers:{'X-L2-Expected-Sequence':'invalid'}})).status,400);
    const servedHtml=await response.text();
    const nonce= /'nonce-([^']+)'/.exec(response.headers.get('content-security-policy-report-only'))[1];
    assert.equal(servedHtml,htmlTemplate.replace('<script type="module"','<script type="module" nonce="'+nonce+'"'));
    assert.equal(Number(response.headers.get('content-length')),Buffer.byteLength(servedHtml));
    assert.equal(response.headers.get('x-content-type-options'),'nosniff');
    assert.match(response.headers.get('content-security-policy'),/object-src 'none'/);
    for(const directive of ["connect-src 'self'","worker-src 'self'","img-src 'self' data: blob:","frame-src 'none'"])assert.ok(response.headers.get('content-security-policy').includes(directive),directive);
    assert.match(response.headers.get('content-security-policy-report-only'),/wasm-unsafe-eval/);
    const noncePolicy=response.headers.get('content-security-policy-report-only');
    assert.ok(response.headers.get('content-security-policy').includes("'nonce-"+nonce+"'"));
    assert.match(response.headers.get('content-security-policy'),/script-src-attr 'none'/);
    assert.match(response.headers.get('content-security-policy'),/wasm-unsafe-eval/);
    assert.match(noncePolicy,/'nonce-[A-Za-z0-9+/=]+'/);
    assert.notEqual((await fetch(base)).headers.get('content-security-policy-report-only'),noncePolicy);
    await fs.writeFile(path.join(root,'index.html'),'corrupt after startup');
    assert.equal((await (await fetch(base)).text()).replace(/ nonce="[^"]+"/,''),htmlTemplate);
    await fs.writeFile(path.join(root,'index.html'),htmlTemplate);
    await fs.writeFile(descriptor,'corrupt after startup');
    const pinned=await fetch(base+'/assets/distribution/release.signed.json');
    assert.deepEqual(await pinned.json(),envelope);
    assert.equal(pinned.headers.get('cache-control'),'no-store');
    await fs.writeFile(descriptor,JSON.stringify(envelope));
    for(const url of ['/editor.mjs','/.production-ready','/assets/distribution/release.json','/pkg/l2_bevy.js']) assert.equal((await fetch(base+url)).status,404,url);
    assert.equal((await fetch(base,{method:'POST'})).status,405);
    assert.equal((await fetch(base,{method:'HEAD'})).status,200);
    await fs.cp(root,next,{recursive:true});
    const blobUrl=base+'/assets/distribution/blobs/'+assets[0].sha256.slice(0,2)+'/'+assets[0].sha256;
    assert.equal(await (await fetch(blobUrl)).text(),asset.toString());
    await fs.writeFile(blob,Buffer.alloc(asset.length));
    assert.equal((await fetch(blobUrl)).status,503);
    assert.equal((await fetch(blobUrl,{method:'HEAD'})).status,503);
    await fs.writeFile(blob,asset);
    const nextHtml=Buffer.from('production v2');
    const nextBootstrap=bootstrap.map(r=>r.name==='index.html'?{name:r.name,bytes:nextHtml.length,sha256:digest(nextHtml)}:r);
    const nextEnvelope=envelopeFor({...JSON.parse(envelope.payload),bootstrap:nextBootstrap,sequence:2});
    await fs.writeFile(path.join(next,'assets/distribution/release.signed.json'),JSON.stringify(nextEnvelope));
    const nextActive={...active,sequence:2,stage:await fs.realpath(next)};
    async function select(value){
      await fs.writeFile(pointer+'.tmp',JSON.stringify(value));
      await fs.rename(pointer+'.tmp',pointer);
    }
    const rejected=new Promise(resolve=>{
      child.stderr.on('data',chunk=>{if(String(chunk).includes('Production refresh rejected:'))resolve();});
    });
    await select(nextActive);
    await Promise.race([rejected,new Promise((_,reject)=>setTimeout(()=>reject(Error('Refresh rejection timeout')),5000).unref())]);
    assert.equal((await (await fetch(base)).text()).replace(/ nonce="[^"]+"/,''),htmlTemplate);
    await fs.writeFile(path.join(next,'index.html'),nextHtml);
    const deadline=Date.now()+10000;
    let html;
    do{
      html=await (await fetch(base)).text();
      if(html==='production v2')break;
      await new Promise(resolve=>setTimeout(resolve,100));
    }while(Date.now()<deadline);
    assert.equal(html,'production v2');
    assert.equal((await (await fetch(base+'/client/1/index.html')).text()).replace(/ nonce="[^"]+"/,''),htmlTemplate);
    assert.equal(await (await fetch(base+'/client/2/index.html')).text(),'production v2');
    assert.deepEqual(await (await fetch(base+'/client/1/assets/distribution/release.signed.json')).json(),envelope);
    assert.equal((await fetch(base+'/client/999/index.html')).status,404);
    assert.equal((await fetch(base+'/client/1/editor.mjs')).status,404);
    assert.equal((await fetch(base,{headers:{'X-L2-Expected-Sequence':'1'}})).status,409);
    assert.equal((await fetch(base,{method:'HEAD'})).headers.get('x-l2-release-sequence'),'2');
    // A third release with different engine bytes must still serve the first engine.
    const third=await fs.mkdtemp(path.join(os.tmpdir(),'l2-third-'));
    try{
      await fs.cp(next,third,{recursive:true});
      const thirdEngine=Buffer.from('export default 3');
      const thirdFiles=files.map((r,i)=>i===0?{name:r.name,bytes:thirdEngine.length,sha256:digest(thirdEngine)}:r);
      const thirdVersion=digest(JSON.stringify({contentVersion,files:thirdFiles}));
      const thirdDir=path.join(third,'assets/distribution/releases',thirdVersion);
      await fs.mkdir(thirdDir,{recursive:true});
      await fs.writeFile(path.join(thirdDir,files[0].name),thirdEngine);
      await fs.writeFile(path.join(thirdDir,files[1].name),engine[1]);
      await fs.writeFile(path.join(third,'.production-ready'),JSON.stringify({schema:1,releaseVersion:thirdVersion}));
      await fs.writeFile(path.join(third,'assets/distribution/release.signed.json'),JSON.stringify(envelopeFor({...JSON.parse(nextEnvelope.payload),sequence:3,files:thirdFiles,releaseVersion:thirdVersion})));
      await select({...active,sequence:3,releaseVersion:thirdVersion,stage:await fs.realpath(third)});
      const until=Date.now()+10000;
      let sequence;
      do{
        sequence=(await fetch(base,{method:'HEAD'})).headers.get('x-l2-release-sequence');
        if(sequence==='3')break;
        await new Promise(resolve=>setTimeout(resolve,100));
      }while(Date.now()<until);
      assert.equal(sequence,'3');
      const oldEngine=await fetch(base+'/assets/distribution/releases/'+releaseVersion+'/'+files[0].name);
      assert.equal(oldEngine.status,200);
      assert.equal(await oldEngine.text(),engine[0].toString());
      assert.equal(oldEngine.headers.get('x-l2-release-sequence'),'2');
      await select({...active,sequence:3,releaseVersion:thirdVersion,stage:await fs.realpath(third),history:[nextActive,active]});
      const exited=once(child,'exit');
      child.kill();
      await exited;
      child=launch();
      const restartedPort=await new Promise((resolve,reject)=>{
        let output='';
        child.stdout.on('data',chunk=>{output+=chunk;const match=output.match(/127\.0\.0\.1:(\d+)/);if(match)resolve(match[1]);});
        child.once('exit',code=>reject(Error('Restarted server exited '+code)));
        child.once('error',reject);
      });
      const restarted='http://127.0.0.1:'+restartedPort;
      assert.equal((await fetch(restarted,{method:'HEAD'})).headers.get('x-l2-release-sequence'),'3');
      const restored=await fetch(restarted+'/assets/distribution/releases/'+releaseVersion+'/'+files[0].name);
      assert.equal(restored.status,200);
      assert.equal(await restored.text(),engine[0].toString());
      assert.equal(restored.headers.get('x-l2-release-sequence'),'2');
      await select(active);
      await new Promise(resolve=>setTimeout(resolve,1200));
      assert.equal((await fetch(restarted,{method:'HEAD'})).headers.get('x-l2-release-sequence'),'3');
      const floorPath=path.join(state,'accepted.json');
      const floor={schema:1,sequence:3,releaseVersion:thirdVersion};
      assert.deepEqual(JSON.parse(await fs.readFile(floorPath,'utf8')),floor);
      const stopped=once(child,'exit');
      child.kill();
      await stopped;
      await assert.rejects(exec(script,['serve',state,keyPath],{timeout:10000}),/Accepted release rollback detected/);
      assert.deepEqual(JSON.parse(await fs.readFile(floorPath,'utf8')),floor);
      await select({...active,sequence:3,releaseVersion:thirdVersion,stage:await fs.realpath(third)});
      for(const invalid of [null,{...floor,sequence:0},{...floor,releaseVersion:'00'.repeat(32)}]){
        await fs.writeFile(floorPath,JSON.stringify(invalid));
        await assert.rejects(exec(script,['serve',state,keyPath],{timeout:10000}),/Invalid accepted release state|Accepted release rollback detected/);
      }
      await fs.writeFile(floorPath,JSON.stringify(floor));
      await select(active);
      await assert.rejects(exec(script,['activate',state,keyPath,next],{timeout:10000}),/Activation sequence must exceed accepted release/);
      assert.deepEqual(JSON.parse(await fs.readFile(pointer,'utf8')),active);
    }finally{await fs.rm(third,{recursive:true,force:true});}

  }finally{
    if(child&&child.exitCode===null&&child.signalCode===null){const exited=once(child,'exit');child.kill();await exited;}
    await fs.rm(root,{recursive:true,force:true});
    await fs.rm(state,{recursive:true,force:true});
    await fs.rm(next,{recursive:true,force:true});
  }
});

import {generateKeyPairSync,createHash,sign} from 'node:crypto';
import {execFile} from 'node:child_process';
import {promisify} from 'node:util';
// Independent fixture for verifying the exact public files and trust bytes.
const productionBootstrapFiles=Object.freeze([
  'index.html','bootstrap.mjs','release-trust.mjs','startup-policy.mjs',
  'release-module-integrity.mjs','release-integrity-probe.mjs',
  'release-signature.mjs','release-freshness.mjs','client-release.mjs',
  'client-launcher.mjs','launcher-transfer.mjs','launcher-aden.svg',
  'asset-fetch.mjs','asset-manager.mjs','asset-manifest.mjs',
  'asset-cache.mjs','asset-worker.mjs','asset-session.mjs',
  'asset-scheduler.mjs','http-transfer.mjs','startup.mjs'
]);
function productionTrustBytes(key){
  return Buffer.from('export const productionMode = true;\nexport const releaseTrustKey = Uint8Array.from(['+Array.from(key).join(',')+']);\n');
}
const exec=promisify(execFile);
test('signed publication stages only verified files and rejects corruption',async()=>{
  const temp=await fs.mkdtemp(path.join(os.tmpdir(),'l2-stage-'));
  const project=path.join(temp,'project');
  const source=fileURLToPath(new URL('../',import.meta.url));
  try{
    await fs.mkdir(path.join(project,'scripts'),{recursive:true});
    await fs.mkdir(path.join(project,'target/release-web/pkg'),{recursive:true});
    await fs.mkdir(path.join(project,'web'),{recursive:true});
    await fs.mkdir(path.join(project,'assets/world/regions/17_22/terrain'),{recursive:true});
  await fs.mkdir(path.join(project,'.local/editor-tools'),{recursive:true});
  await fs.copyFile(new URL('../.local/editor-tools/l2-build.exe',import.meta.url),path.join(project,'.local/editor-tools/l2-build.exe'));
    for(const name of [...productionBootstrapFiles,'l2pack.mjs','l2pack-index.mjs','l2pack-fetch.mjs'])
      await fs.copyFile(path.join(source,'web',name),path.join(project,'web',name));
    await fs.writeFile(path.join(project,'web/editor.mjs'),'excluded');
    await fs.writeFile(path.join(project,'target/release-web/pkg/l2_bevy.js'),'export default function(){}');
    await fs.writeFile(path.join(project,'target/release-web/pkg/l2_bevy_bg.wasm'),Buffer.from([0,97,115,109,1,0,0,0]));
    const asset=Buffer.from('fixture terrain');
    await fs.writeFile(path.join(project,'assets/world/regions/17_22/terrain/height.bin'),asset);
    const {privateKey,publicKey}=generateKeyPairSync('ed25519');
    const priv=path.join(temp,'private.pem'),pub=path.join(temp,'public.der');
    await fs.writeFile(priv,privateKey.export({format:'pem',type:'pkcs8'}));
    await fs.writeFile(pub,publicKey.export({format:'der',type:'spki'}));
    await exec(script,['publish','production'],{cwd:project,env:{...process.env,L2_RELEASE_SIGNING_KEY:priv,L2_RELEASE_SEQUENCE:'1'}});
    await assert.rejects(exec(script,['publish','production'],{cwd:project,env:{...process.env,L2_RELEASE_SIGNING_KEY:priv,L2_RELEASE_SEQUENCE:'1'}}),/Production sequence must increase/);
    const stage=dest=>exec(script,['stage',pub,dest,'--production'],{cwd:project});
    const dest=path.join(temp,'production');
    await stage(dest);
    await exec(script,["verify-stage",dest,pub],{cwd:project});
    await assert.rejects(fs.access(path.join(project,'assets/distribution')));
    assert.match(await fs.readFile(path.join(dest,'release-trust.mjs'),'utf8'),/productionMode = true/);
    await fs.access(path.join(dest,'.production-ready'));
    for(const name of ['editor.mjs','workspace.css','workspace.mjs','pkg','assets/world','assets/distribution/release.json']) await assert.rejects(fs.access(path.join(dest,name)));
    await assert.rejects(stage(dest));
    const state=path.join(temp,'state');
    await fs.mkdir(state);
    const activate=(dir,key=pub)=>exec(script,['activate',state,key,dir]);
    await activate(dest);
    const pointer=path.join(state,'active.json');
    const first=await fs.readFile(pointer,'utf8');
    assert.equal(JSON.parse(first).sequence,1);
    await assert.rejects(activate(dest),/Activation sequence must increase/);
    await fs.mkdir(path.join(state,'activation.lock'));
    await assert.rejects(activate(dest),/EEXIST/);
    await fs.rmdir(path.join(state,'activation.lock'));
    assert.equal(await fs.readFile(pointer,'utf8'),first);
    await exec(script,['publish','production','--l2pack'],{cwd:project,env:{...process.env,L2_RELEASE_SIGNING_KEY:priv,L2_RELEASE_SEQUENCE:'2'}});
    const next=path.join(temp,'next');
    await stage(next);
    const signed=JSON.parse(await fs.readFile(path.join(next,'assets/distribution/release.signed.json'),'utf8'));
    const transport=JSON.parse(signed.payload).transport;
    assert.equal(transport.packs.length,1);
    const packPath=path.join(next,'assets/distribution/packs',transport.packs[0].sha256+'.l2pack');
    const originalPack=await fs.readFile(packPath);
    await fs.writeFile(packPath,Buffer.alloc(originalPack.length));
    await assert.rejects(activate(next),/Invalid production file/);
    assert.equal(await fs.readFile(pointer,'utf8'),first);
    await fs.writeFile(packPath,originalPack);
    const nextHtml=path.join(next,'index.html');
    const originalHtml=await fs.readFile(nextHtml);
    await fs.writeFile(nextHtml,Buffer.alloc(originalHtml.length));
    await assert.rejects(activate(next),/Invalid production file/);
    assert.equal(await fs.readFile(pointer,'utf8'),first);
    await fs.writeFile(nextHtml,originalHtml);
    await activate(next);
    const activated=JSON.parse(await fs.readFile(pointer,'utf8'));
    assert.equal(activated.sequence,2);
    assert.deepEqual(activated.history,[{schema:1,sequence:1,releaseVersion:JSON.parse(first).releaseVersion,stage:await fs.realpath(dest)}]);
    await assert.rejects(activate(dest),/Activation sequence must increase/);
    const hash=createHash('sha256').update(asset).digest('hex');
    await fs.writeFile(path.join(project,'target/release-web/distribution/blobs',hash.slice(0,2),hash),'corrupt');
    const broken=path.join(temp,'broken');
    await assert.rejects(stage(broken),/Invalid distribution file/);
    await assert.rejects(fs.access(path.join(broken,'.production-ready')));
    assert.deepEqual(await fs.readFile(path.join(dest,'assets/distribution/blobs',hash.slice(0,2),hash)),asset);
  }finally{await fs.rm(temp,{recursive:true,force:true});}
});
