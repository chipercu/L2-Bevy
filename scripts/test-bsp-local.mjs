import test from 'node:test';
import assert from 'node:assert/strict';
import {spawn} from 'node:child_process';
import {once} from 'node:events';
import {createServer} from 'node:net';
import {get} from 'node:http';
import {existsSync} from 'node:fs';

async function localServer(t,mode){
  const socket = createServer();
  socket.listen(0,'127.0.0.1');
  await once(socket,'listening');
  const {port} = socket.address();
  await new Promise(resolve => socket.close(resolve));
  const server = spawn(process.execPath,['scripts/serve.mjs',mode],{
    windowsHide:true, env:{...process.env,L2_STATIC_MESH_DIR:'',VITE_SSL_DIR:'missing-test-directory',VITE_DEV_PORT:String(port)}
  });
  t.after(() => server.kill());
  const address = 'http://127.0.0.1:'+port+'/';
  await new Promise((resolve,reject) => {
    let output = '';
    server.once('error',reject);
    server.once('exit',code=>reject(Error('Server exited '+code+' '+output)));
    server.stderr.on('data',chunk=>output+=chunk);
    server.stdout.on('data',chunk=>{
      output += chunk;
      if (output.includes('listen 127.0.0.1:'+port)) resolve();
    });
  });
  const status = (url,headers={}) => new Promise((resolve,reject)=>{
    get(address+url,{headers},res=>{res.resume(); resolve(res.statusCode);}).once('error',reject);
  });
  return {address,status,port};
}

test('release preview excludes editor modules, source assets and local APIs', {timeout:15000}, async t=>{
  const {address,status}=await localServer(t,'--local-release');
  assert.equal(await status(''),200);
  assert.match(await (await fetch(address+'release-trust.mjs')).text(),/localMode='release'/);
  for(const route of ['editor.mjs','workspace.css','workspace.mjs','asset-compiler/sources','asset-compiler/status',
    'bsp-project','bsp-local/catalog','static-mesh/inventory','assets/world/bsp/visual-preview/visual-solids.bsv1','pkg/l2_bevy.js'])
    assert.equal(await status(route),404,route);
});

test('local BSP server needs no certificates and only accepts its own loopback host', {timeout:15000}, async t => {
  const {address,status,port}=await localServer(t,'--local-bsp');
  assert.match(await (await fetch(address+'release-trust.mjs')).text(),/localMode='editor'/);
  assert.equal(await status(''),200);
  for(const file of ['workspace.mjs','workspace.css','bsp-edit.mjs'])assert.equal(await status(file),200);
  assert.equal(await status('asset-compiler/sources',{Origin:'null'}),403);
  assert.equal((await fetch(address+'bsp-local/draft',{method:'POST',body:'{}'})).status,403);
  assert.equal(await status('static-mesh.mjs'),200);
  assert.equal(await status('static-glb.mjs'),200);
  assert.equal(await status('asset-compiler.mjs'),200);
  assert.equal(await status('asset-compiler/status',{Host:'example.org'}),403);
  assert.equal(await status('asset-compiler/status',{Origin:'null'}),403);
  assert.equal(await status('asset-compiler/catalog.json'),200);
  assert.equal(await status('asset-compiler/example.glb'),404);
  assert.equal(await status('data/static-mesh/catalog.json'),404);
  const {token,state}=await (await fetch(address+'asset-compiler/status')).json();
  assert.match(token,/^[a-f0-9]{64}$/);
  assert.equal(state,'idle');
  const origin=address.slice(0,-1);
  const post=async (route,headers)=> (await fetch(address+'asset-compiler/'+route,{method:'POST',headers})).status;
  for(const route of ['glb','terrain']){
    assert.equal(await status('asset-compiler/'+route),404);
    assert.equal(await post(route,{origin}),403);
    assert.equal(await post(route,{'x-l2-token':token}),403);
    assert.equal(await post(route,{origin:'https://example.org','x-l2-token':token}),403);
  }
  assert.equal(await post('glb?path=test',{origin,'x-l2-token':token}),404);
  assert.equal(await status('static-mesh/inventory',{Host:'example.org'}),403);
  assert.equal((await fetch(address+'static-mesh/inventory',{method:'POST'})).status,405);
  if(existsSync('original_unr/17_22.unr')){
    const data=await (await fetch(address+'static-mesh/inventory')).json();
    assert.equal(data.regions[0].actors.length,1933);
    assert(!JSON.stringify(data).includes('rawHex'));
  }
  assert.equal(await status('',{Host:'example.org'}),403);
  assert.equal(await status('',{'Sec-Fetch-Site':'cross-site'}),403);
  assert.equal(await status('Cargo.toml'),404);
  for(const origin of ['https://example.org','null','http://localhost:'+port]){
    const res=await fetch(address+'bsp-project',{method:'POST',headers:{origin,'content-type':'application/json'},body:'{}'});
    assert.equal(res.status,403);
  }
  assert.equal((await fetch(address+'bsp-project',{method:'POST',body:'{}'})).status,403);
  assert.equal((await fetch(address+'bsp-local/game',{method:'POST'})).status,403);
});
