import {clientFile} from "./client-sources.mjs";
import test from 'node:test';
import assert from 'node:assert/strict';
import {spawn} from 'node:child_process';
import {once} from 'node:events';
import {createServer} from 'node:net';
import {get} from 'node:http';
import {existsSync,readFileSync,mkdtempSync,mkdirSync,copyFileSync,writeFileSync,rmSync} from 'node:fs';
import {join} from 'node:path';
import {tmpdir} from 'node:os';
import {editorFixture} from "./editor-fixture.mjs";
import {clientRoot} from "./client-sources.mjs";
import {scanPackage} from '../tools/l2-world-extractor/materials/package-tables.mjs';
import {openPackage} from '../tools/l2-world-extractor/legacy/unreal-package.mjs';
import {readTexture,rgba} from '../tools/l2-world-extractor/textures.mjs';
import {readMaterialProperties} from '../tools/l2-world-extractor/materials/properties.mjs';
async function isolatedEditor(t){
  const start=editorFixture(t);
  const root=mkdtempSync(join(tmpdir(),"l2-http-"));
  t.after(()=>rmSync(root,{recursive:true,force:true,maxRetries:5}));
  mkdirSync(join(root,".local/editor-tools"),{recursive:true});
  copyFileSync(".local/editor-tools/asset-index.exe",join(root,".local/editor-tools/asset-index.exe"));
  return {root,start:()=>start(root)};
}

test("native WASM encodings and lighting edits stay compatible with publication",async t=>{
  const {root,start}=await isolatedEditor(t);
  const {lightStore}=await import("./light-store.mjs");
  const base=Buffer.alloc(36);
  base.write("L2E1");base.writeUInt32LE(1,4);base[31]=14;
  mkdirSync(join(root,"assets/world/environment"),{recursive:true});
  writeFileSync(join(root,"assets/world/environment/lights.l2e"),base);
  mkdirSync(join(root,"web"));
  const wasm=join(root,"web/test.wasm");
  writeFileSync(wasm,base);
  const origin=await start(),url=origin+"/bsp-local/lights";
  for(const encoding of ["br","gzip","identity"]){
    const res=await fetch(origin+"/test.wasm",{headers:{"accept-encoding":encoding}});
    assert.equal(res.headers.get("content-encoding"),encoding==="identity"?null:encoding);
    assert.deepEqual(Buffer.from(await res.arrayBuffer()),base);
  }
  writeFileSync(wasm,Buffer.concat([base,base]));
  const rebuilt=await fetch(origin+"/test.wasm",{headers:{"accept-encoding":"br"}});
  assert.deepEqual(Buffer.from(await rebuilt.arrayBuffer()),Buffer.concat([base,base]));
  assert.equal((await fetch(url,{method:"POST",headers:{"content-type":"application/json"},body:"{}"})).status,403);
  const {revision}=await (await fetch(url)).json();
  const store=lightStore(root);
  assert.equal(revision,store.load().revision);
  const save=changes=>fetch(url,{method:"POST",headers:{origin,"content-type":"application/json"},body:JSON.stringify({revision,changes})});
  assert.equal((await save({0:{zone:0}})).status,400);
  const saved=await save({0:{brightness:110}});
  assert.equal(saved.status,200);
  assert.equal((await saved.json()).revision,store.load().revision);
  assert.equal((await save({})).status,409);
  const bytes=await (await fetch(origin+"/assets/world/environment/lights.l2e")).arrayBuffer();
  assert.deepEqual(Buffer.from(bytes),Buffer.from(store.load().data));
});

async function localServer(t,mode,withoutNode=mode==="--local-bsp"){
  const socket = createServer();
  socket.listen(0,'127.0.0.1');
  await once(socket,'listening');
  const {port} = socket.address();
  await new Promise(resolve => socket.close(resolve));
  const sandbox=mkdtempSync(join(tmpdir(),"l2-local-server-"));
  t.after(()=>rmSync(sandbox,{recursive:true,force:true}));
  const editor=mode==="--local-bsp";
  const env={...process.env};
  if(withoutNode){
    for(const key of Object.keys(env))if(key.toLowerCase()==="path")delete env[key];
    env.PATH=sandbox;
  }
  const server = spawn(editor?".local/editor-tools/l2-editor-server.exe":process.execPath,editor?[]:['scripts/serve.mjs',mode],{
    windowsHide:true, env:{...env,L2_BSP_PROJECT_DIR:sandbox,VITE_SSL_DIR:'missing-test-directory',VITE_DEV_PORT:String(port)}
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

test("BSP catalog, images, recovery and saved runtime work without Node on PATH",{
  skip:!existsSync("content/Maps/17_22/BSP/base/surfaces.json")||!existsSync("content/.registry/registry.json")
},async t=>{
  const {address}=await localServer(t,"--local-bsp");
  const get=async key=>{
    const response=await fetch(address+key);
    assert.equal(response.status,200,key);
    return response;
  };
  const catalog=await (await get("bsp-local/catalog")).json();
  assert.ok(catalog["172/0"].wall);
  const graphs=await (await get("bsp-local/graphs")).json();
  assert.ok(graphs.roots[-316]);
  const image=Buffer.from(await (await get("assets/bsp-local/-316.png")).arrayBuffer());
  assert.equal(image.toString("ascii",1,4),"PNG");
  const state=await (await get("bsp-project")).json();
  const post=async (key,token)=>fetch(address+key,{method:"POST",
    headers:{origin:new URL(address).origin,"content-type":"application/json"},
    body:JSON.stringify({draft:state.draft,previous:state.version,token})});
  const draft=await post("bsp-local/draft",null);
  assert.equal(draft.status,200);
  const {token}=await draft.json();
  assert.equal((await post("bsp-project",null)).status,400);
  const saved=await post("bsp-project",token);
  assert.equal(saved.status,200);
  const {version}=await saved.json();
  const packet=Buffer.from(await (await get("bsp-local/game?version="+version)).arrayBuffer());
  assert.equal(packet.toString("ascii",0,8),"L2BSP001");
});

test("UNR inventory and cached HTTP response work without Node on PATH",{
  skip:!existsSync(clientFile("Maps/17_22.unr"))||!existsSync(clientFile("Maps/17_23.unr"))
},async t=>{
  const {address}=await localServer(t,"--local-bsp",true);
  const url=address+"static-mesh/inventory";
  const response=await fetch(url);
  assert.equal(response.status,200);
  const body=await response.text();
  assert.deepEqual(JSON.parse(body).regions.map(r=>r.summary.actors),[1933,473]);
  assert(!/rawHex|frameHex|"tags"/.test(body));
  assert.equal(await (await fetch(url)).text(),body);
});

import {importGraph} from "../web/material-import.mjs";
import {fresh,make,connect,plan,lower,stages} from "../web/material-model.mjs";

test("dynamic stages are bounded, ordered and never flattened in one input",async()=>{
  const doc=fresh();
  // Test both second-layer stages with their own UV input.
  for(const type of ["overlay","specular"]){
    const layered=fresh();
    layered.nodes.push(make("environment",3,0,0,[1]),make(type,4,0,0,[1,3,1]));
    layered.nodes[1].inputs[0]=4;
    assert.equal(lower(layered).layers[0],type==="overlay"?-3:-1);
    layered.nodes.push(make(type==="overlay"?"specular":"overlay",5,0,0,[4,3,1]));
    layered.nodes[1].inputs[0]=5;
    if(type==="overlay")assert.deepEqual(lower(layered).layers,[-6,0,5,0]);
    else assert.throws(()=>lower(layered),/Порядок/);
  }
  const projected=fresh();
  projected.nodes.push(make("environment",3,0,0,[1]),make("envOpacity",4,0,0,[1,3]));
  projected.nodes[1].inputs[0]=4;
  assert.deepEqual(lower(projected).layers,[-11,0,2,0]);
  projected.nodes[3].inputs[1]=1;
  assert.throws(()=>lower(projected),/TexEnvMap/);
  for(const [i,type] of stages.entries()){
    if(["overlay","specular","envOpacity"].includes(type))continue;
    const input=doc.nodes[1].inputs[0];
    const n=make(type,i+3,12,160,[input,1]);
    doc.nodes.push(n);
    doc.nodes[1].inputs[0]=n.id;
  }
  const {color,normal,profile}=lower(doc);
  assert.equal(profile.length,28);
  assert.deepEqual(color.map(n=>n.type),["color","output"]);
  assert.equal(normal[0].id,1);
  doc.nodes.at(-1).values[0]=0.5;
  assert.throws(()=>lower(doc));
  doc.nodes.at(-1).values[0]=1;
  doc.nodes[1].inputs[1]=3;
  assert.throws(()=>lower(doc),/после смешивания/);
  const root={id:"M",path:"Test.Material",ir:{op:"blend",tags:[{name:"FrameBufferBlending",value:2}]},
    links:[{property:"Material",targetId:"T"}]};
  const nodes=new Map([["T",{id:"T",kind:"texture",path:"Test.Base",links:[]}]]);
  const copy=await importGraph(root,nodes,async()=>({image:"f".repeat(64)}));
  assert.equal(lower(copy).profile[26],2);
  assert.equal(copy.origin,root.path);
  const leaf={...root,ir:{op:"shader",tags:[{name:"AlphaTest",value:true}]},
    links:["Diffuse","Opacity"].map(property=>({property,targetId:"T"}))};
  const leafCopy=await importGraph(leaf,nodes,async()=>({image:"a".repeat(64)}));
  assert.deepEqual(lower(leafCopy).profile.slice(-2),[1,0.5]);
  assert.match(leafCopy.notes[0],/AlphaRef/);
  leaf.ir.tags.push({name:"AlphaRef",value:19});
  const explicit=await importGraph(leaf,nodes,async()=>({image:"a".repeat(64)}));
  assert.deepEqual(lower(explicit).profile.slice(-2),[1,19/255]);
  assert.deepEqual(explicit.notes,[]);
  root.links[0].targetId="missing";
  await assert.rejects(importGraph(root,nodes),/вход/);
});

test("import old TexEnvMap snapshot, keep reflection, mask and alpha cut with blending",async()=>{
  const nodes=new Map();
  function source(id,op,inputs={},values={}){
    const n={id,path:"Test."+id,classPath:"Engine."+id,kind:op?"material":"texture",
      links:Object.entries(inputs).map(([property,targetId])=>({property,targetId})),
      ir:{op,status:"unsupported",tags:Object.entries(values).map(([name,value])=>({name,value}))}};
    nodes.set(id,n);
    return n;
  }
  source("A");source("B");
  const env=source("TexEnvMap","unsupported",{Material:"B"});
  source("Shader","shader",{Diffuse:"A",Specular:"TexEnvMap",SpecularityMask:"A",Opacity:"A"});
  const root=source("FinalBlend","blend",{Material:"Shader"},{AlphaTest:true,AlphaRef:160,FrameBufferBlending:2});
  const image=async n=>({image:n.id.toLowerCase().repeat(64)});
  const graph=await importGraph(root,nodes,image),plan=lower(graph);
  assert.deepEqual(plan.layers,[-1,1,3,0]);
  assert.deepEqual(plan.profile.slice(-2),[4,160/255]);
  assert.equal(graph.nodes.filter(n=>n.type==="texture").length,2);
  assert.equal(plan.extra[1].at(-2).type,"channel");
  assert.equal(plan.extra[0][0].image,"b".repeat(64));
  const shader=nodes.get("Shader");
  shader.links=shader.links.filter(l=>l.property!=="Opacity");
  assert.equal(lower(await importGraph(shader,nodes,image)).profile[26],0);
  const pan=source("TexPanner","pan",{Material:"B"},{PanRate:0.25,PanDirection:[1024,0,256]});
  const combo=source("Combiner","combine",{Material1:"A",Material2:pan.id,Mask:"A"});
  combo.ir.tags=[{name:"CombineOperation",symbol:"CO_AlphaBlend_With_Mask",value:5}];
  assert.deepEqual(lower(await importGraph(combo,nodes,image)).layers,[-2,0.25,3,0]);
  combo.links[1].targetId="B";
  assert.equal(lower(await importGraph(combo,nodes,image)).color.at(-2).type,"combine");
  env.links[0].targetId="Shader";
  await assert.rejects(importGraph(root,nodes,image),/плоскую/);
  env.links.length=0;
  await assert.rejects(importGraph(root,nodes,image),/плоскую/);
});

test("material editor blocks cycles, invalid inputs and out-of-range parameters",()=>{
  const doc=fresh();
  doc.nodes.push(make("mix",3,0,0,[1,1]),make("channel",4,0,0,[3]));
  connect(doc,3,2,0);
  assert.deepEqual(plan(doc).map(n=>n.id),[1,3,2]);
  assert.throws(()=>connect(doc,4,3,2),/Цикл/);
  doc.nodes[2].inputs[2]=4;
  assert.throws(()=>plan(doc),/Цикл/);
  doc.nodes[2].inputs[2]=null;
  doc.nodes[2].values[0]=2;
  assert.throws(()=>plan(doc));
  assert.throws(()=>connect(doc,2,3,0));
});

test("local graph saves, previews, reloads, assigns and clears a material", {timeout:30000},async t=>{
  const {address}=await localServer(t,"--local-bsp");
  const {token}=await (await fetch(address+"asset-compiler/status")).json();
  const url=address+"asset-compiler/materials";
  const post=(route,data)=>fetch(url+route,{method:"POST",headers:{origin:address.slice(0,-1),"x-l2-token":token,
    "content-type":Buffer.isBuffer(data)?"application/octet-stream":"application/json"},body:Buffer.isBuffer(data)?data:JSON.stringify(data)});
  assert.equal((await fetch(url+"/save",{method:"POST"})).status,403);
  const doc=fresh();
  const raw=Buffer.from([1,0,0,0,1,0,0,0,254,170,64,128]);
  const {image}=await (await post("/image",raw)).json();
  doc.nodes[0]={...make("texture",1,0,0),image};
  const sample=await post("/preview",{graph:doc});
  assert.equal(sample.status,200);
  assert.deepEqual([...new Uint8Array(await sample.arrayBuffer()).slice(0,4)],[254,170,64,128]);
  const cube=structuredClone(doc);
  cube.nodes.push(make("cube",3,0,0,[1,1,1,1,1,1]),make("environment",4,0,0,[3]));
  cube.nodes[1].inputs[0]=4;
  const cubePixels=await post("/preview",{graph:cube});
  assert.equal(cubePixels.status,200);
  assert.deepEqual([...new Uint8Array(await cubePixels.arrayBuffer()).slice(0,4)],[254,170,64,128]);
  const vertex=structuredClone(doc);
  vertex.nodes.push(make("coordinates",3,0,0,[1]),make("vertex",4,0,0),make("vertexMix",5,0,0,[3,1,4]));
  vertex.nodes[1].inputs[0]=5;
  const mask=await (await post("/draft",{graph:vertex})).json();
  assert.deepEqual(mask.layers,[-4,0,2,0]);
  vertex.nodes[2].values[0]=2;
  const two=await (await post("/draft",{graph:vertex})).json();
  assert.deepEqual(two.layers,[-10,0,2,0]);
  assert.equal(two.uvChannel,2);
  assert.equal(two.secondaryUV,0);
  const uv=structuredClone(vertex);
  uv.nodes[1].inputs[0]=3;
  const alternate=await (await post("/draft",{graph:uv})).json();
  assert.equal(alternate.uvChannel,2);
  assert.equal((await fetch(address+"bsp-local/terrain?slot=t:17_22:0&draft="+alternate.ref)).status,422);
  vertex.nodes[2].values[0]=4;
  assert.equal((await post("/draft",{graph:vertex})).status,422);
  const seq=structuredClone(doc);
  seq.nodes.push(make("color",3,0,0),make("sequence",4,0,0,[1,3]));
  seq.nodes[1].inputs[0]=4;
  seq.nodes[3].values=[0,0,0,0.1,1,0,0,0,0];
  const frames=await post("/preview",{graph:seq});
  assert.equal(frames.status,200);
  const rgba=new Uint8Array(await frames.arrayBuffer());
  assert.equal(rgba.length,3*65536);
  assert.deepEqual([...rgba.slice(0,4)],[254,170,64,128]);
  assert.deepEqual([...rgba.slice(-4)],[56,203,176,255]);
  const dual=structuredClone(doc);
  dual.nodes.push(make("pan",3,0,0,[1]),make("overlay",4,0,0,[1,3,1]),
    make("environment",5,0,0,[1]),make("specular",6,0,0,[4,5,1]));
  dual.nodes[1].inputs[0]=6;
  const spec=await (await post("/draft",{graph:dual})).json();
  assert.deepEqual(spec.layers,[-5,0.1,5,0]);
  assert.equal(spec.profile[3],1/16);
  const save=await post("/save",{revision:0,id:null,graph:doc});
  assert.equal(save.status,200);
  const {materials:[material]}=await save.json();
  assert.equal(material.alpha,true);
  assert.deepEqual(material.graph,doc);
  assert.equal((await post("/save",{revision:0,id:material.id,graph:doc})).status,409);
  assert.equal((await post("/assign",{revision:1,id:material.id,target:"../bad"})).status,422);
  const target="b:352/4";
  const bound=await (await post("/assign",{revision:1,id:material.id,target})).json();
  assert.equal(bound.targets[target].digest,material.digest);
  assert.equal((await (await fetch(url)).json()).bindings[target],material.id);
  const bytes=await (await fetch(address+"assets/textures/"+material.digest+".ktx2")).arrayBuffer();
  assert.equal(Buffer.from(bytes).subarray(1,7).toString(),"KTX 20");
  const cleared=await (await post("/assign",{revision:2,id:null,target})).json();
  assert.deepEqual(cleared.targets,{});
  doc.nodes.push(make("color",3,0,0),make("normal",4,0,0,[1,3]),make("emissive",5,0,0,[4]));
  doc.nodes[1].inputs[0]=5;
  const draft=await (await post("/draft",{graph:doc})).json();
  assert.equal(draft.size,128);
  assert.equal((await (await fetch(url)).json()).revision,3);
  assert.equal((await fetch(address+"assets/textures/"+draft.normal+".ktx2")).status,200);
  assert.equal((await fetch(address+"assets/bsp-local/"+draft.ref+".ktx2")).status,200);
  const pixels=await post("/preview",{graph:doc});
  assert.equal((await pixels.arrayBuffer()).byteLength,131072);
  const changed=await (await post("/save",{revision:3,id:material.id,graph:doc})).json();
  const fx=changed.materials[0];
  assert.equal(fx.digest,material.digest);
  assert.notEqual(fx.ref,material.ref);
  assert.equal(fx.profile[26],2);
  assert.equal(fx.profile[22],1);
  assert.equal(fx.normal.length,64);
  const env=make("environment",6,0,0,[3]),layer=make("specular",7,0,0,[1,6,3]);
  doc.nodes.push(env,layer);
  doc.nodes.find(n=>n.type==="normal").inputs[0]=7;
  const layered=await (await post("/draft",{graph:doc})).json();
  assert.deepEqual(layered.layers,[-1,1,3,0]);
  const ktx=Buffer.from(await (await fetch(address+"assets/bsp-local/"+layered.ref+".ktx2")).arrayBuffer());
  assert.equal(ktx.readUInt32LE(32),3);
  const preview=await post("/preview",{graph:doc});
  assert.equal((await preview.arrayBuffer()).byteLength,4*65536);
  if(existsSync("content/.registry/registry.json")){
    const terrain="t:17_22:0";
    const before=await (await fetch(url)).json();
    assert.equal(before.terrainSlots.length,14);
    assert.equal((await post("/assign",{revision:4,id:material.id,target:terrain})).status,422);
    const saved=await (await post("/save",{revision:4,id:material.id,graph:seq})).json();
    assert.equal(saved.revision,5);
    const bound=await (await post("/assign",{revision:5,id:material.id,target:terrain})).json();
    assert.equal(bound.targets[terrain].animation.count,3);
    const packet=async()=>Buffer.from(await (await fetch(address+"bsp-local/terrain")).arrayBuffer());
    const data=await packet();
    assert.equal(data.toString("ascii",0,4),"L2TP");
    assert.equal(data.toString("ascii",8,12),"L2T2");
    assert.equal(data.readFloatLE(56),3);
    assert.equal((await post("/assign",{revision:6,id:null,target:terrain})).status,200);
    assert.equal((await packet()).toString("ascii",8,12),"L2T1");
  }
});

test('release preview excludes editor modules, source assets and local APIs', {timeout:15000}, async t=>{
  const {address,status}=await localServer(t,'--local-release');
  assert.equal(await status("assets/characters/MFighter.glb"),404);
  assert.equal(await status(''),200);
  assert.match(await (await fetch(address+'release-trust.mjs')).text(),/localMode='release'/);
  for(const route of ['editor.mjs','static-world.mjs','model-studio.mjs','material-graph.mjs','material-studio.mjs','material-model.mjs','material-preview.mjs','material-import.mjs','asset-compiler/materials','bsp-local/graphs','asset-compiler/placements.json','workspace.css','workspace.mjs','content-browser.mjs','media-browser.mjs','asset-compiler/content','asset-compiler/content.json','asset-compiler/sources','asset-compiler/tables','asset-compiler/source-root','asset-compiler/status',
    'bsp-project','bsp-local/catalog','static-mesh/inventory','assets/world/bsp/visual-preview/visual-solids.bsv1','pkg/l2_bevy.js'])
    assert.equal(await status(route),404,route);
});

test('local BSP server needs no certificates and only accepts its own loopback host', {timeout:15000}, async t => {
  const {address,status,port}=await localServer(t,'--local-bsp');
  assert.equal(await status("editor.mjs",{"Sec-Fetch-Site":"cross-site"}),403);
  assert.equal(await status("%2e%2e%2fCargo.toml"),403);
  assert.equal(await status("bad%xx"),400);
  const head=await fetch(address+"editor.mjs?v=1",{method:"HEAD"});
  assert.equal(head.status,200);
  assert.equal(head.headers.get("cross-origin-opener-policy"),"same-origin");
  assert.equal(head.headers.get("cross-origin-embedder-policy"),"require-corp");
  assert.equal(+head.headers.get("content-length"),readFileSync("web/editor.mjs").length);
  assert.equal((await head.arrayBuffer()).byteLength,0);
  const parallel=await Promise.all(Array.from({length:12},async()=> (await fetch(address+"asset-compiler/status")).json()));
  assert.equal(new Set(parallel.map(p=>p.token)).size,1);
  assert.equal(typeof await (await fetch(address+"bsp-local/environment")).json(),"boolean");
  const fighter="content/characters/MFighter.glb";
  if(existsSync(fighter)){
    const response=await fetch(address+"assets/characters/MFighter.glb");
    assert.equal(response.status,200);
    assert.deepEqual(Buffer.from(await response.arrayBuffer()),readFileSync(fighter));
  }
  assert.equal(await status("assets/characters/MFighter.ukx"),404);
  assert.match(await (await fetch(address+'release-trust.mjs')).text(),/localMode='editor'/);
  assert.equal(await status(''),200);
  for(const file of ['workspace.mjs','workspace.css','content-browser.mjs','model-studio.mjs','media-browser.mjs','bsp-edit.mjs'])assert.equal(await status(file),200);
  assert.equal(await status('asset-compiler/sources',{Origin:'null'}),403);
  assert.equal((await fetch(address+'bsp-local/draft',{method:'POST',body:'{}'})).status,403);
  assert.equal(await status('static-mesh.mjs'),200);
  assert.equal(await status('static-glb.mjs'),200);
  assert.equal(await status('static-world.mjs'),200);
  assert.equal(await status('material-graph.mjs'),200);
  assert.equal(await status('asset-compiler/placements.json',{Host:'example.org'}),403);
  assert.equal(await status('asset-compiler.mjs'),200);
  assert.equal(await status('asset-compiler/status',{Host:'example.org'}),403);
  assert.equal(await status('asset-compiler/status',{Origin:'null'}),403);
  assert.equal(await status('asset-compiler/content.json'),200);
  assert.equal(await status('asset-compiler/example.glb'),404);
  assert.equal(await status('asset-compiler/catalog.json?revision=../draft'),404);
  assert.equal(await status('asset-compiler/catalog.json?revision='+'0'.repeat(64)),404);
  assert.equal(await status('data/static-mesh/catalog.json'),404);
  const {token,state}=await (await fetch(address+'asset-compiler/status')).json();
  assert.match(token,/^[a-f0-9]{64}$/);
  assert.equal(state,'idle');
  const origin=address.slice(0,-1);
  const post=async (route,headers)=> (await fetch(address+'asset-compiler/'+route,{method:'POST',headers})).status;
  for(const route of ['glb','rebuild','surfaces','batch','attributes','placements','plan','trial','terrain','content','source-root','tables','preview']){
    assert.equal(await status('asset-compiler/'+route),404);
    assert.equal(await post(route,{origin}),403);
    assert.equal(await post(route,{'x-l2-token':token}),403);
    assert.equal(await post(route,{origin:'https://example.org','x-l2-token':token}),403);
  }
  assert.equal(await status("asset-compiler/plan-report"),404);
  assert.ok([409,422].includes(await post("trial",{origin,"x-l2-token":token,"x-l2-source":"stale"})));
  assert.ok([409,422].includes(await post("plan",{origin,"x-l2-token":token,"x-l2-source":"stale"})));
  assert.equal(await post('glb?path=test',{origin,'x-l2-token':token}),404);
  assert.equal(await status('static-mesh/inventory',{Host:'example.org'}),403);
  assert.equal((await fetch(address+'static-mesh/inventory',{method:'POST'})).status,405);
  if(existsSync(clientFile('Maps/17_22.unr'))){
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

test("editor switches client roots without merging packages or changing a rejected selection",
  {skip:!existsSync(".local/editor-tools/asset-index.exe")},async t=>{
    const restart=editorFixture(t);
    const project=mkdtempSync(join(tmpdir(),"l2-sources-"));
    t.after(()=>rmSync(project,{recursive:true,force:true}));
    mkdirSync(join(project,".local/editor-tools"),{recursive:true});
    copyFileSync(".local/editor-tools/asset-index.exe",join(project,".local/editor-tools/asset-index.exe"));
    const first=join(project,"Первый клиент"),second=join(project,"Second");
    for(const dir of [first,second])mkdirSync(join(dir,"StaticMeshes"),{recursive:true});
    writeFileSync(join(first,"StaticMeshes/Test.usx"),"1");
    writeFileSync(join(second,"StaticMeshes/Test.usx"),"22");
    const origin=await restart(project);
    const url=origin+"/asset-compiler/";
    const token=async()=> (await (await fetch(url+"status")).json()).token;
    const post=async(path,key,remove=false)=>fetch(url+"source-root",{method:"POST",
      headers:{origin,"X-L2-Token":key,"Content-Type":"application/json"},body:JSON.stringify({path,remove})});
    const key=await token();
    const mesh="1".repeat(64)+".glb";
    const dir=join(project,"content/.registry/meshes");
    mkdirSync(dir,{recursive:true});
    writeFileSync(join(dir,mesh),"fixture");
    const model=await fetch(url+mesh);
    assert.equal(model.status,200);
    assert.equal(model.headers.get("content-type"),"model/gltf-binary");
    assert.equal(await model.text(),"fixture");
    assert.equal((await fetch(url+mesh+"?raw=1")).status,404);
    assert.equal((await fetch(url+"f".repeat(64)+".glb")).status,404);
    const invalid=(body,type="application/json")=>fetch(url+"source-root",{method:"POST",
      headers:{origin,"X-L2-Token":key,"Content-Type":type},body});
    assert.equal((await invalid("[]")).status,400);
    assert.equal((await invalid("invalid")).status,400);
    assert.equal((await invalid("{}","text/plain")).status,415);
    assert.equal((await invalid(" ".repeat(16385))).status,413);
    // A catalog request can compile every material in the owner's Content.
    // Exercise it here against the isolated project, even on a cold cache.
    const catalogResponse=await fetch(url+"catalog.json");
    assert.equal(catalogResponse.status,200);
    assert.deepEqual((await catalogResponse.json()).models,[]);
    assert.equal(clientRoot(project),null);
    assert.deepEqual(await (await fetch(url+"sources")).json(),[]);
    assert.equal((await post(first,"bad")).status,403);
    assert.equal((await fetch(url+"source-root")).status,404);
    assert.deepEqual((await (await post(first,key)).json()).paths,[first]);
    assert.equal((await post("relative",key)).status,422);
    assert.equal((await post(project,key)).status,422);
    assert.equal((await post(first+"\n"+second,key)).status,400);
    assert.equal(clientRoot(project),first);
    const catalog=(await fetch(url+"sources")).headers.get("x-l2-catalog");
    const inspect=(file,token)=>fetch(url+"tables",{method:"POST",headers:{
      origin,"X-L2-Token":token,"X-L2-Catalog":catalog,"Content-Type":"application/json"
    },body:JSON.stringify({file})});
    assert.equal((await inspect("StaticMeshes/Test.usx","bad")).status,403);
    assert.equal((await inspect("../Test.usx",key)).status,404);
    assert.equal((await inspect("StaticMeshes/Test.usx",key)).status,422);
    const preview=(ref,level=0,file="StaticMeshes/Empty.usx")=>fetch(url+"preview",{method:"POST",
      headers:{origin,"X-L2-Token":key,"X-L2-Catalog":catalog,"Content-Type":"application/json"},
      body:JSON.stringify({file,ref,level})});
    for(const ref of [0,-1,0.5,"1",1000001])assert.equal((await preview(ref)).status,400);
    for(const level of [-1,16,null])assert.equal((await preview(1,level)).status,400);
    assert.equal((await preview(1,0,"../Test.usx")).status,404);
    const header=Buffer.alloc(36);
    header.writeUInt32LE(0x9e2a83c1);
    header.writeUInt32LE((37<<16)|123,4);
    writeFileSync(join(first,"StaticMeshes/Empty.usx"),header);
    const empty=await inspect("StaticMeshes/Empty.usx",key);
    assert.equal(empty.status,200);
    assert.equal((await preview(1)).status,422);
    assert.deepEqual(await empty.json(),{version:123,license:37,flags:0,nameCount:0,imports:[],exports:[]});
    const stale=await fetch(url+"glb",{method:"POST",headers:{origin,"X-L2-Token":key,"X-L2-Source":encodeURIComponent(second)}});
    assert.equal(stale.status,409);
    for(const route of ["batch","placements"]){
      const request=source=>fetch(url+route,{method:"POST",
        headers:{origin,"X-L2-Token":key,"X-L2-Source":encodeURIComponent(source)}});
      assert.equal((await request(second)).status,409);
      assert.equal((await request(first)).status,400);
    }
    assert.deepEqual((await (await post(second,key)).json()).paths,[second,first]);
    assert.equal((await inspect('StaticMeshes/Test.usx',key)).status,409);
    assert.equal((await preview(1)).status,409);
    await restart(project);
    assert.equal((await post(first,key)).status,403);
    assert.deepEqual((await (await post(undefined,await token())).json()).paths,[second,first]);
    assert.deepEqual(await (await fetch(url+"sources")).json(),[{kind:"mesh",name:"StaticMeshes/Test.usx",bytes:2}]);
    assert.equal((await post(first,await token())).status,200);
    assert.equal((await (await fetch(url+"sources")).json()).find(f=>f.name.endsWith("/Test.usx")).bytes,1);
    const next=await token();
    assert.deepEqual((await (await post(first,next,true)).json()).paths,[second]);
    assert.deepEqual((await (await post(second,next,true)).json()).paths,[]);
    assert.equal(clientRoot(project),null);
    assert(existsSync(join(first,"StaticMeshes/Test.usx")));
  });

async function inspectSource(t){
  const {root,start}=await isolatedEditor(t);
  writeFileSync(join(root,".local/editor-settings.ini"),"[sources]\nroot="+clientRoot()+"\n");
  const origin=await start(),url=origin+"/asset-compiler/";
  const {token}=await (await fetch(url+"status")).json();
  const catalog=(await fetch(url+"sources")).headers.get("x-l2-catalog");
  return async (route,input)=>{
    const res=await fetch(url+route,{method:"POST",headers:{origin,"content-type":"application/json","x-l2-token":token,"x-l2-catalog":catalog},body:JSON.stringify(input)});
    assert.equal(res.status,200,input.file);
    return route==="tables"?res.json():Buffer.from(await res.arrayBuffer());
  };
}
const referenceFiles=["StaticMeshes/GL_sl_st.usx","Textures/GL_sl_tx.utx",
  "StaticMeshes/GL_V_S.usx","Textures/GL_CV_LOD_T.utx","Maps/17_22.unr","Maps/17_23.unr"];
test("Rust package metadata matches reference tables and resolves a mesh texture",{
  skip:!existsSync(".local/editor-tools/asset-index.exe")||!referenceFiles.every(f=>existsSync(clientFile(f))),
  timeout:30000
},async t=>{
  const request=await inspectSource(t);
  let textureRef;
  for(const file of referenceFiles){
    const source=readFileSync(clientFile(file));
    const expected=scanPackage(source,file,{textureMetadata:false});
    const inspect=lookup=>request("tables",{file,lookup});
    const actual=await inspect();
    for(const field of ["version","license","flags","nameCount","imports","exports"]){
      assert.deepEqual(actual[field],expected[field],file+" "+field);
    }
    if(file===referenceFiles[0]){
      textureRef=actual.imports.find(r=>r.path.toLowerCase()==="gl_sl_tx.stone004");
      assert.ok(textureRef);
    }
    if(file===referenceFiles[1]){
      const target=await inspect([textureRef.path,textureRef.classPackage+"."+textureRef.className]);
      assert.equal(target.exports[target.lookup-1].path.toLowerCase(),"gl_sl_tx.stone004");
      assert.equal(target.exports[target.lookup-1].classPath,"Engine.Texture");
    }
  }
});

// Exercise a representative mip chain for each available format. No fixture pixels are stored in Git.
for(const [file,formats] of [
  ["Textures/GL_sl_tx.utx",[[5,"BGRA8"]]],
  ["Textures/GL_CV_LOD_T.utx",[[3,"DXT1"],[7,"DXT3"]]],
  ["Textures/Foliage.utx",[[8,"DXT5"]]]
]){
  test("Rust source preview matches reference pixels and material links in "+file,{
    skip:!existsSync(".local/editor-tools/asset-index.exe")||!existsSync(clientFile(file)),timeout:30000
  },async t=>{
    const request=await inspectSource(t);
    const original=openPackage(clientFile(file));
    let raw;
    const table=scanPackage(readFileSync(clientFile(file)),file,{onPackage:p=>{raw=p;}});
    async function preview(e,level=0){
      const bytes=await request("preview",{file,ref:e.ref,level});
      const split=bytes.indexOf(10);
      assert.ok(split>0);
      const meta=JSON.parse(bytes.subarray(0,split));
      assert.equal(meta.path,e.path);
      return {meta,pixels:bytes.subarray(split+1)};
    }
    for(const [format,label] of formats){
      const e=table.exports.find(r=>r.texture?.format===format&&(format!==5||r.name==="Stone004"));
      assert.ok(e,label);
      const t=readTexture(original,original.exports[e.ref-1]);
      for(const [level,mip] of t.mips.entries()){
        const {meta,pixels}=await preview(e,level);
        assert.deepEqual(meta,{path:e.path,format:label,width:mip.w,height:mip.h,levels:t.mips.length,level});
        assert.ok(pixels.equals(rgba(mip,t.f,t.palette)),e.path+" mip "+level);
      }
      await assert.rejects(preview(e,t.mips.length));
    }
    for(const e of table.exports.filter(e=>e.classPath==="Engine.Shader")){
      const {meta,pixels}=await preview(e);
      assert.equal(pixels.length,0);
      const {tags}=readMaterialProperties(raw.data,raw.names,e);
      assert.deepEqual(meta.fields,tags.filter(t=>t.index===null&&[3,5].includes(t.type)).map(t=>
        t.type===3?{name:t.name,value:t.decoded.value}:{name:t.name,ref:t.decoded.ref}));
    }
  });
}
