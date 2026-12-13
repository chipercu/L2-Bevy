import test from 'node:test';
import assert from 'node:assert/strict';
import fs from 'node:fs/promises';
import os from 'node:os';
import path from 'node:path';
import {spawn} from 'node:child_process';
import {once} from 'node:events';
import {fileURLToPath} from 'node:url';
const script=fileURLToPath(new URL('./serve-production.mjs',import.meta.url));
test('production HTTP boundary',async()=>{
  const root=await fs.mkdtemp(path.join(os.tmpdir(),'l2-prod-'));
  let child;
  try{
    await fs.mkdir(path.join(root,'assets/distribution'),{recursive:true});
    const releaseVersion='ab'.repeat(32);
    await fs.writeFile(path.join(root,'assets/distribution/release.signed.json'),JSON.stringify({payload:JSON.stringify({releaseVersion})}));
    const launch=()=>spawn(process.execPath,[script,root],{env:{...process.env,L2_PRODUCTION_PORT:'0'},stdio:['ignore','pipe','pipe']});
    child=launch();
    assert.notEqual((await once(child,'exit'))[0],0);
    await fs.writeFile(path.join(root,'.production-ready'),JSON.stringify({schema:1,releaseVersion}));
    await fs.writeFile(path.join(root,'index.html'),'production');
    await fs.writeFile(path.join(root,'editor.mjs'),'private editor');
    await fs.symlink(path.join(root,'editor.mjs'),path.join(root,'bootstrap.mjs'));
    child=launch();
    const port=await new Promise((resolve,reject)=>{
      let output='';
      child.stdout.on('data',chunk=>{output+=chunk;const match=output.match(/127\.0\.0\.1:(\d+)/);if(match)resolve(match[1]);});
      child.once('exit',code=>reject(Error('Server exited '+code)));
      child.once('error',reject);
    });
    const base='http://127.0.0.1:'+port;
    const response=await fetch(base);
    assert.equal(response.status,200);
    assert.equal(await response.text(),'production');
    assert.equal(response.headers.get('x-content-type-options'),'nosniff');
    for(const url of ['/editor.mjs','/bootstrap.mjs','/.production-ready','/assets/distribution/release.json','/pkg/l2_bevy.js']) assert.equal((await fetch(base+url)).status,404,url);
    assert.equal((await fetch(base,{method:'POST'})).status,405);
    assert.equal((await fetch(base,{method:'HEAD'})).status,200);
  }finally{
    if(child&&child.exitCode===null){const exited=once(child,'exit');child.kill();await exited;}
    await fs.rm(root,{recursive:true,force:true});
  }
});
