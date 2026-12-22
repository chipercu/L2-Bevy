import {bspTargets} from "../scripts/material-store.mjs";
import {brushFrame} from "../scripts/bsp-materials.mjs";
import {bspBase,compileFiles} from "../scripts/bsp-project.mjs";
import {clientFile} from "../scripts/client-sources.mjs";
import test from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import {compileScene,loadScene,revision,visible,recordOffset,uvNeighbors} from "../web/bsp-scene.mjs";
import {replay,selectGeometry} from "../web/bsp-selection.mjs";
import {openProject,projectPaths} from "../scripts/bsp-project.mjs";

test("uncompiled BSP texture bases follow Location minus PrePivot exactly once",()=>{
  const polygon={base:[7,8,9],textureU:[2,0,0],textureV:[0,2,0]};
  const frame=brushFrame({Location:{x:-50,y:30,z:4},PrePivot:{x:1,y:-2,z:4}},polygon);
  assert.deepEqual(frame,{origin:[-44,40,9],axes:[polygon.textureU,polygon.textureV]});
  assert.throws(()=>brushFrame({location:[0,0,0]},polygon));
});

test("editor paths separate work, generated cells and previous installations",()=>{
  const root=path.resolve("project"),paths=projectPaths(root);
  assert.equal(paths.dir,path.join(root,"content/Maps/17_22/BSP"));
  assert.equal(paths.cache,undefined);
  assert.equal(paths.legacy,path.join(root,"data/bsp-project/17_22"));
});

const base=revision;
const sample={base,points:[[0,0,0],[2,0,0],[0,2,0]],faces:[{vertices:[0,1,2],kind:"solid"}]};
test("BSP editor and game retain unwrapped UVs at the original corners after a move",()=>{
  const face={...sample.faces[0],size:[128,256],origin:[-81984,147456,-128],axes:[[2,0,0],[0,0,-2]]};
  const mesh={...sample,faces:[face]};
  for(const game of [false,true]){
    const {bytes}=compileScene(mesh,{base,moves:[[0,3,2,0,1]]},{game});
    const view=new DataView(bytes.buffer);
    const coords=Array.from({length:6},(_,i)=>view.getFloat32(12+3*24+28+4*i,true));
    assert.deepEqual(coords,[1,-1,4.125,-1,1,-2.5625]);
  }
});

test("UV edits align the whole source face, preserve other corners and undo without drift",()=>{
  const face={kind:"solid",material:-8,size:[128,256],origin:[-81920,147456,0],axes:[[1,0,0],[0,0,1]]};
  const mesh={base,points:[[0,0,0],[1,0,0],[0,1,0],[1,1,0],[2,0,0]],
    polygons:new Map([["1/4",[0,1]],["2/4",[2]]]),
    faces:[{...face,key:"1/4",vertices:[0,1,2]},{...face,key:"1/4",vertices:[1,3,2]},
      {...face,key:"2/4",vertices:[1,4,3],origin:[-81960,147456,265]}]};
  const match=uvNeighbors(mesh,mesh.faces[0],new Map());
  assert.deepEqual(match,[{key:"2/4",offset:[40,-9]}]);
  assert.deepEqual(uvNeighbors(mesh,mesh.faces[0],new Map([["2/4",[1,2]]]))[0].offset,[41,-7]);
  assert.deepEqual(uvNeighbors(mesh,mesh.faces[0],new Map(),{"b:1/4":{ref:1}}),[]);
  const moves=[["uv","1/4",...match[0].offset]];
  for(const game of [false,true]){
    const bake=moves=>compileScene(mesh,{base,moves},{game});
    const original=bake([]),aligned=bake(moves);
    const start=recordOffset(original.bytes),before=new DataView(original.bytes.buffer),after=new DataView(aligned.bytes.buffer);
    assert.deepEqual(original.header,aligned.header);
    assert.deepEqual(original.bytes.slice(start+112),aligned.bytes.slice(start+112));
    for(const at of [start,start+56])for(let i=0;i<3;i++)for(const k of [0,1]){
      const pos=at+28+i*8+k*4;
      assert.equal(after.getFloat32(pos,true)-before.getFloat32(pos,true),match[0].offset[k]/face.size[k]);
    }
    assert.deepEqual(bake([...moves,["uv","1/4",0,0]]).bytes,original.bytes);
    assert.deepEqual(bake([]).bytes,original.bytes);
    assert.deepEqual(bake([...moves,[0,3,1,0,0]]).points,bake([[0,3,1,0,0]]).points);
  }
  mesh.faces[2].axes=[[0,1,0],[0,0,1]];
  assert.deepEqual(uvNeighbors(mesh,mesh.faces[0],new Map()),[]);
  for(const row of [["uv","9/0",0,1],["uv","1/4",NaN,0],["uv","1/4",0,16385],["uv","1/4",1,0,0]])
    assert.throws(()=>compileScene(mesh,{base,moves:[row]}));
});

test("compiled material table is shared across faces and preserves raw UVs",()=>{
  const program={kind:"wavePreview",motion:[0.1,0.1,0.1,0.1,0.05,0.05],tint:[0.35,0.85,1,150/255]};
  const face={...sample.faces[0],program,material:-316,kind:"water",size:[128,256],
    origin:[-81984,147456,-128],axes:[[2,0,0],[0,0,-2]]};
  const bake=(other,game)=>compileScene({...sample,faces:[face,{...face,program:other}]},{base,moves:[]},{game});
  for(const game of [true,false]){
    const {bytes}=bake(program,game);
    const offset=recordOffset(bytes);
    assert.equal(offset,12+3*24+52);
    const v=new DataView(bytes.buffer);
    assert.equal(v.getInt32(offset-48,true),-316);
    assert.equal(v.getFloat32(offset-24,true),Math.fround(0.1));
    assert.equal(v.getFloat32(offset+28,true),1);
    assert.throws(()=>recordOffset(bytes.slice(0,offset-1)));
  }
  assert.throws(()=>bake({...program,motion:[0,0,0,0,0,NaN]},false));
  assert.throws(()=>bake({...program,tint:[0,0,0,0]},true),/Конфликт/);
});

test("local BSP material changes only the render key and retains source UVs",()=>{
  const face={...sample.faces[0],key:"352/4",material:-77,size:[128,256],origin:[-81984,147456,-128],axes:[[2,0,0],[0,0,-2]]};
  const mesh={...sample,faces:[face]};
  const bindings={"b:352/4":{ref:0x10000001,size:512,alpha:true}};
  const {bytes}=compileScene(mesh,{base,moves:[]},{bindings});
  const start=recordOffset(bytes),v=new DataView(bytes.buffer);
  assert.equal(v.getInt32(start+4,true),-77);
  assert.equal(v.getUint32(start+12,true),0x10000001);
  assert.equal(v.getFloat32(start+28,true),1);
  assert.equal(mesh.faces[0].material,-77);
});

test("pivot rotation, scale, old translation, undo and invalid edits",()=>{
  const turn=[0,[0,1,2],0,0,90,"rotate"];
  const scale=[0,[0,1,2],2,1,1,"scale"];
  const points=replay(sample,[turn,scale,[0,3,0,0,10]]);
  assert.deepEqual(points.map(p=>p.map(x=>Math.round(x*100))),[[300,0,1],[300,200,1],[-100,0,1]]);
  assert.deepEqual(replay(sample,[]),sample.points);
  for(const row of [[0,[2],0,-3000,0],[0,[],1,2,3],[0,[1,1],1,2,3],[1,0,1,1,1],
      [0,3,1,0,1,"scale"],[0,3,361,0,0,"rotate"],[0,3,1,1,1,"other"]])
    assert.throws(()=>replay(sample,[row]));
  assert.throws(()=>compileScene(sample,{base:"other",moves:[]}));
});
test("hidden and isolated faces are independent of game service filtering",()=>{
  const game={game:true,hidden:new Set([1])};
  for(const kind of ["water","sheet","solid","sky"])assert(visible({kind},1,game));
  for(const kind of ["anti","portal","waterAnti"])assert(!visible({kind},1,game));
  assert(!visible({kind:"sheet"},1,{only:new Set([2])}));
  assert(!visible({kind:"sheet"},1,{disabled:new Set(["sheet"])}));
  assert.equal(compileScene(sample,{base,moves:[]},{hidden:new Set([0])}).shown,0);
});
const dir=bspBase(".")+"/";
const bci=dir+"diagnostic-collision.bci1",csv=dir+"surface-triangles.bscsv";
const skip=![bci,csv].every(f=>fs.existsSync(f));
const read=f=>Uint8Array.from(fs.readFileSync(f)).buffer;
test("installed sheet index, source faces, f64 replay, move isolated water",{skip},async()=>{
  const sheets=read(csv);
  const m=await loadScene(read(bci),sheets);
  assert.deepEqual([m.faces.length,m.points.length,m.polygons.size,m.brushes.size],[9806,5107,1239,289]);
  const hit=m.faces.findIndex(f=>f.kind==="water");
  const water=selectGeometry(m,hit,"face");
  assert.equal(water.triangles.length,4);
  assert(water.ids.every(i=>i>=4818));
  const scene=compileScene(m,{base,moves:[[hit,water.ids,0,250,0]]},{game:true});
  assert.equal(scene.shown,9552);
  assert.equal(m.faces.find(f=>f.key==="392/0").kind,"portal");
  assert.equal(scene.cells.size,21);
  assert.deepEqual(scene.points.slice(0,4818),m.points.slice(0,4818));
  for(const i of water.ids)assert.equal(scene.points[i][1],m.points[i][1]+0.25);
  new Uint8Array(sheets)[21]^=1;
  await assert.rejects(()=>loadScene(read(bci),sheets));
});

// Compare actual game records (after cell sorting) against native node
// loops. Use both sides of the portal plane, including the room beyond.
function checkPassages(mesh,packet,{polygons,positions,nodes,surfaces}){
  const sub=(a,b)=>a.map((x,i)=>x-b[i]);
  const cross=([x,y,z],[u,v,w])=>[y*w-z*v,z*u-x*w,x*v-y*u];
  const dot=(a,b)=>a.reduce((n,x,i)=>n+x*b[i],0);
  function blocks(points,p,d){
    const t=sub(p,points[0]);
    for(let i=2;i<points.length;i++){
      const e=sub(points[i-1],points[0]),f=sub(points[i],points[0]);
      const h=cross(d,f),det=dot(e,h);
      if(Math.abs(det)<1e-7)continue;
      const q=cross(t,e),u=dot(t,h)/det,v=dot(d,q)/det;
      if(u>=-1e-6&&v>=-1e-6&&u+v<=1.000001&&Math.abs(dot(f,q)/det)<175)return true;
    }
    return false;
  }
  const ue=([x,y,z])=>[x*100-81920,z*100+147456,y*100];
  const reference=polygons.filter(({ids},i)=>ids.length>=3&&!(surfaces[nodes[i].surface].word&1))
    .map(({ids})=>ids.map(i=>positions[i]));
  const drawn=[];
  let retired=0;
  for(let at=recordOffset(packet);at<packet.length;at+=56){
    const id=packet.readUInt32LE(at),style=packet.readUInt32LE(at+12);
    if(style===7){
      assert(mesh.faces[id].retired);
      retired++;
    }else if(style){
      drawn.push([16,20,24].map(k=>{
        const v=packet.readUInt32LE(at+k);
        return ue([0,1,2].map(j=>packet.readDoubleLE(12+24*v+8*j)));
      }));
    }
  }
  assert.equal(retired,1760);
  assert.equal(drawn.length,8173);
  let tested=0;
  for(const ids of mesh.polygons.values()){
    if(mesh.faces[ids[0]]?.kind!=="portal")continue;
    const points=ids.flatMap(i=>mesh.faces[i].vertices.map(v=>ue(mesh.points[v])));
    const center=[0,1,2].map(k=>points.reduce((s,p)=>s+p[k],0)/points.length);
    const n=cross(sub(points[1],points[0]),sub(points[2],points[0]));
    const d=n.map(x=>x/Math.hypot(...n)),side=[d[1],-d[0],0];
    const width=Math.max(...points.map(p=>Math.abs(dot(side,sub(p,center)))));
    const height=Math.max(...points.map(p=>Math.abs(p[2]-center[2])));
    const nearby=faces=>faces.filter(loop=>[0,1].every(k=>
      loop.some(p=>p[k]<center[k]+300)&&loop.some(p=>p[k]>center[k]-300)));
    const expected=nearby(reference),actual=nearby(drawn);
    for(const x of [-.6,-.3,0,.3,.6])for(const y of [-.6,-.3,0,.3,.6]){
      const p=center.map((v,k)=>v+x*width*side[k]+(k===2?y*height:0));
      const blocked=expected.some(loop=>blocks(loop,p,d));
      if(!x&&!y)assert(!blocked);
      assert.equal(actual.some(loop=>blocks(loop,p,d)),blocked,mesh.faces[ids[0]].key+" "+p);
      tested++;
    }
  }
  assert.equal(tested,500);
  const [id]=mesh.polygons.get("172/0");
  assert(id>=9806);
  assert(selectGeometry(mesh,id,"face").triangles.every(i=>i>=9806));
  assert.deepEqual(mesh.polygons.get("193/2"),[]);
  assert.deepEqual(mesh.polygons.get("241/1"),[]);
}

// Compare the emitted packet (including cell reordering) with the Model400
// table, independent of the editor's UV helper and keyed by triangle ID.
async function checkPaving(catalog,packet){
  const {openPackage}=await import("./l2-world-extractor/legacy/unreal-package.mjs");
  const {coordinateTables,readModelTables}=await import("./l2-world-extractor/legacy/bsp-model400.mjs");
  const {data,positions,vectors}=coordinateTables(openPackage(clientFile("Maps/17_22.unr")));
  const model=readModelTables(data,positions,"Model400",()=>true);
  const {surfaces}=model;
  const byFace=new Map(surfaces.map(s=>[s.ref+"/"+s.face,s]));
  const mesh=await loadScene(read(bci),read(csv),catalog);
  checkPassages(mesh,packet,model);
  if(catalog["352/4"].size&&catalog["323/4"].size){
    const face=mesh.faces[mesh.polygons.get("352/4")[0]];
    const match=uvNeighbors(mesh,face,new Map()).find(m=>m.key==="323/4");
    assert.deepEqual(match.offset,[70,-64]);
    const aligned=compileScene(mesh,{base,moves:[["uv",face.key,...match.offset]]},{game:true});
    assert.deepEqual(uvNeighbors(mesh,face,aligned.offsets).find(m=>m.key==="323/4").offset,match.offset);
  }
  let checked=0,street=0;
  for(let pos=recordOffset(packet);pos<packet.length;pos+=56){
    const face=mesh.faces[packet.readUInt32LE(pos)],frame=byFace.get(face.key);
    if(!frame||!face.size||face.kind!=="solid"||!/floor|wallll/i.test(face.name))continue;
    assert.equal(packet.readInt32LE(pos+4),frame.material);
    for(let j=0;j<3;j++){
      const vertex=packet.readUInt32LE(pos+16+4*j);
      assert.equal(vertex,face.vertices[j]);
      const [x,y,z]=mesh.points[vertex];
      const delta=[100*x-81920,100*z+147456,100*y].map((v,k)=>v-positions[frame.base][k]);
      for(let k=0;k<2;k++){
        const [u,v,w]=vectors[frame.vectors[1+k]];
        const expected=delta[0]*u+delta[1]*v+delta[2]*w;
        const actual=packet.readFloatLE(pos+28+j*8+k*4);
        // The packet may canonicalize signed zero.
        assert(actual===Math.fround(expected/face.size[k]),face.key);
      }
      checked++;
      if(face.key==="165/4")street++;
    }
  }
  assert(checked>0);
  if(catalog["165/4"].size)assert.equal(street,207*3);
}

test("saved game build reloads exact edits, protects current revision and checks chunk hashes",{skip},async t=>{
  const root=fs.mkdtempSync(path.join(os.tmpdir(),"bsp-test-"));
  t.after(()=>fs.rmSync(root,{recursive:true,force:true}));
  const p=await openProject(".",root);
  const draft={base,moves:[[9573,3,0,0.01,0]]};
  assert.deepEqual(p.recover(),{token:null});
  const {token}=p.autosave({draft,previous:null,token:null});
  assert.deepEqual(p.recover(),{token,draft});
  assert.throws(()=>p.autosave({draft,previous:null,token:null}));
  assert.throws(()=>p.autosave({draft:{base,moves:[[99999,3,1,1,1]]},previous:null,token}));
  assert.throws(()=>p.save(draft,null));
  assert.deepEqual(p.recover(),{token,draft});
  const {version,manifest}=p.save(draft,null,token);
  assert.deepEqual(p.recover(),{token:null});
  assert.throws(()=>p.autosave({draft,previous:null,token}));
  assert.equal(manifest.chunks,21);
  if(fs.existsSync(clientFile("Textures/FX_E_T.utx"))&&fs.existsSync(clientFile("Maps/17_22.unr"))){
    assert.deepEqual(p.textures.get(-316)?.size,[256,256]);
    const nodes=new Map(p.graphs.nodes.map(n=>[n.id,n]));
    const water=nodes.get(p.graphs.roots[-316]);
    assert.equal(water.ir.op,"shader");
    assert.equal(water.ir.profile.kind,"wavePreview");
    assert.deepEqual(p.textures.get(-316).program.motion,[0.1,0.1,0.1,0.1,0.05,0.05]);
    assert.equal(p.textures.get(-316).program.tint[3],150/255);
    const reflection=nodes.get(water.links.find(l=>l.property==="Diffuse").targetId);
    assert.equal(reflection.ir.op,"combine");
    assert.equal(reflection.ir.tags.find(t=>t.name==="CombineOperation").symbol,"CO_Add_With_Mask_Modulation");
    assert.equal(water.ir.status,"unsupported");
    assert.deepEqual(water.ir.order,[]);
    const wave=nodes.get(reflection.links.find(l=>l.property==="Material1").targetId);
    assert.equal(wave.ir.op,"oscillate");
    assert.equal(wave.ir.status,"linked");
    assert.deepEqual(wave.ir.order,[wave.links.find(l=>l.property==="Material").targetId,wave.id]);
  }
  if(fs.existsSync(clientFile("Maps/17_22.unr"))&&fs.existsSync(clientFile("Textures/GL_V_T.utx"))){
    assert(p.textures.size>0);
    assert(manifest.textured>0);
    for(const [key,origin,axes] of [
      ["352/4",[-83179,157028.90625,4772],[[0,2,0],[-2,0,0]]],
      ["323/4",[-80011,153153.90625,1315],[[0,2,0],[-2,0,0]]],
      ["142/4",[-91470.0078125,151544.09375,-3654],[[2,0,0],[0,2,0]]],
      ["320/2",[178.90625,-634.53125,43],[[0,0,-0.5],[-0.5,0,0]]]
    ]){
      assert.deepEqual(p.catalog[key].origin,origin);
      assert.deepEqual(p.catalog[key].axes,axes);
    }
  }
  assert.deepEqual(p.get().draft,draft);
  assert.throws(()=>p.save(draft,null));
  assert.throws(()=>p.save({base,moves:[[99999,3,1,1,1]]},version));
  assert.equal(p.get().version,version);
  const bytes=p.build(version);
  if(p.textures.has(-220)&&fs.existsSync(clientFile("Maps/17_22.unr")))await checkPaving(p.catalog,bytes);
  const count=p.catalog["172/0"]?.wall?10187:9806;
  assert.equal(bytes.length,recordOffset(bytes)+count*56);
  if(p.textures.has(-316))assert.equal(bytes.subarray(0,8).toString(),"BSPED277");
  if(p.textures.has(-368)){
    assert.equal(p.textures.get(-368).binding.profile[26],2);
    const node=p.graphs.nodes.find(n=>n.id===p.graphs.roots[-49]);
    const source={id:node.id,hash:node.packageHash,ref:node.ref};
    const linked={id:node.id,source,ref:0x10000002,graph:{size:256},digest:"8".repeat(64)};
    const other={...linked,id:"test",ref:0x10000003,source:null};
    const state={materials:[linked,other],bindings:{}};
    const keys=Object.keys(bspTargets(".",state));
    assert.equal(keys.length,44);
    state.bindings[keys[0]]=other.id;
    const edited=bspTargets(".",state);
    assert.equal(edited[keys[0]].id,other.id);
    assert.equal(edited[keys[1]].id,linked.id);
    source.hash="0".repeat(64);
    assert.deepEqual(Object.keys(bspTargets(".",state)),[keys[0]]);
    const tent=p.textures.get(-49).binding;
    assert.equal(tent.profile[26],1);
    assert.equal(tent.profile[27],0.5);
    assert(Object.values(p.catalog).every(f=>f.content&&f.size));
    const draw=[];
    for(let at=recordOffset(bytes);at<bytes.length;at+=56)draw.push(bytes.readUInt32LE(at+12));
    assert.equal(draw.filter(id=>id===tent.ref).length,220);
    assert(!draw.includes(1));
  }
  if(manifest.game){
    const file=path.join(root,"runtime/scene.l2b");
    const game=p.game(version);
    assert.deepEqual(p.release(),game);
    assert.equal(game.subarray(0,8).toString(),"L2BSP001");
    let pos=8;
    const section=()=>{
      const length=game.readUInt32LE(pos);
      pos+=length+4;
      return game.subarray(pos-length,pos);
    };
    const indices=section();
    assert.equal(indices.readUInt32LE(12),9540);
    assert.deepEqual(section(),bytes);
    assert.deepEqual(section(),fs.readFileSync(dir+"zones.bzp1"));
    const count=game.readUInt32LE(pos);
    pos+=4;
    assert.ok(count>0);
    const ids=new Set();
    for(let i=0;i<count;i++){
      ids.add(game.readInt32LE(pos));pos+=4;
      assert.equal(section().subarray(1,7).toString(),"KTX 20");
    }
    assert.ok(ids.has(-316));
    assert.equal(ids.size,count);
    assert.equal(pos,game.length);
    assert.throws(()=>p.game("base"),/Другая версия/);
    fs.appendFileSync(file,"bad");
    assert.deepEqual(p.game(version),game);
    assert.deepEqual(fs.readFileSync(file),game);
  }
  const start=recordOffset(bytes);
  assert.deepEqual(Array.from({length:count},(_,i)=>bytes.readUInt32LE(start+56*i)).sort((a,b)=>a-b),
    Array.from({length:count},(_,i)=>i));
  assert.deepEqual(fs.readdirSync(path.join(root,version)).sort(),["edits.json","manifest.json"]);
  assert.deepEqual(p.build(version),bytes);
  assert(!fs.existsSync(path.join(root,"cache")));
  manifest.files["vertices.bin"]="bad";
  fs.writeFileSync(path.join(root,version,"manifest.json"),JSON.stringify(manifest));
  assert.throws(()=>p.build(version),/Повреждён чанк/);
});

test("previous BSP project is read in place and next save only persists edits and manifest",{skip},async t=>{
  const root=fs.mkdtempSync(path.join(os.tmpdir(),"bsp-layout-"));
  t.after(()=>fs.rmSync(root,{recursive:true,force:true}));
  const source=path.join(root,dir);
  fs.mkdirSync(source,{recursive:true});
  for(const file of [bci,csv])fs.copyFileSync(file,path.join(source,path.basename(file)));
  const paths=projectPaths(root);
  const old=await openProject(root,paths.legacy);
  const draft={base,moves:[[9573,3,0,0.01,0]]};
  const {version,manifest}=old.save(draft,null);
  assert.deepEqual(fs.readdirSync(path.join(paths.legacy,version)).sort(),["edits.json","manifest.json"]);
  const pending={base,moves:[]};
  const {token}=old.autosave({draft:pending,previous:version,token:null});
  const p=await openProject(root);
  assert.deepEqual(p.get().draft,draft);
  assert.deepEqual(p.recover(),{token,draft:pending});
  assert.deepEqual(p.build(version),old.build(version));
  const next=p.save(pending,version,token);
  assert.equal(old.get().version,version);
  assert.deepEqual(old.recover(),{token,draft:pending});
  assert.ok(fs.existsSync(path.join(paths.dir,next.version,"edits.json")));
  assert(!fs.existsSync(path.join(root,"target/editor-cache")));
  const reopened=await openProject(root);
  assert.equal(reopened.get().version,next.version);
  assert.deepEqual(reopened.get().draft,pending);
  assert.deepEqual(reopened.recover(),{token:null});
});

import {projectChart,containsTriangle,inspectLightmaps} from "../scripts/bsp-lightmaps.mjs";

test("lightmap mapping uses world coordinates, atlas offsets and all triangle corners",()=>{
  const chart={matrix:[2,0,0,0,0,0,0,0,0,-3,0,0,4,8,0,1],rect:[12,24,16,16]};
  assert.deepEqual(projectChart(chart,[1,99,2]),[18,26]);
  const node={p:[0,0,1,5]};
  const loop=[[0,0,5],[4,0,5],[4,4,5],[0,4,5]];
  const triangle=[[0,0,5],[2,2,5],[0,4,5]];
  assert.ok(containsTriangle(node,loop,triangle));
  assert.ok(containsTriangle(node,[...loop].reverse(),triangle));
  assert.ok(!containsTriangle(node,loop,[...triangle.slice(1),[1,5,5]]));
  assert.ok(!containsTriangle(node,loop,[...triangle.slice(1),[1,1,6]]));
  assert.ok(!containsTriangle(node,[loop[0],loop[1],loop[1],loop[3]],triangle));
});

test("installed BSP lightmaps bind by zone and match the saved UV channels",{
  skip:skip||!["17_22","17_23"].every(r=>fs.existsSync(clientFile("Maps/"+r+".unr")))||
    !fs.existsSync(".local/editor-tools/asset-index.exe")
},async()=>{
  const result=await (await openProject(process.cwd())).lightmaps();
  const {charts,images,nodes,corners,error,local,sun,comparison}=result;
  assert.deepEqual([charts.length,nodes,corners,local,sun],[764,1299,6111,1768,1173]);
  assert.ok(error<0.000016);
  assert.equal(new Set(images).size,8);
  assert.equal(new Set(charts.map(c=>c.key)).size,689);
  assert.equal(new Set(charts.flatMap(c=>c.sources.map(([id])=>id))).size,59);
  assert.equal(comparison.total,comparison.matched+comparison.uncertain+comparison.withoutChart);
  assert.equal(comparison.matched,charts.reduce((n,c)=>n+c.triangles,0));
  const control=inspectLightmaps(process.cwd(),"17_23");
  assert.deepEqual([control.charts.length,control.corners,control.local,control.sun],[1,4,0,8]);
  assert.equal(new Set(control.images).size,8);
});

test("native cells match browser replay, UV lock, effects and signed cell ordering",()=>{
  const points=[[-65,0,0],[-64,0,0],[-65,0,1],[64,0,1],[64,0,0],[65,0,0]];
  const face={key:"1/0",material:-2,flags:0x80000000,kind:"solid",size:[256,256],axes:[[1,0,0],[0,1,0]],origin:[0,1,2]};
  const faces=[{...face,vertices:[0,1,2]},{...face,key:"2/0",vertices:[3,4,5]}];
  const mesh={points,faces,base:"test",polygons:new Map([["1/0",[0]],["2/0",[1]]])};
  const draft={base:"test",moves:[["uv","1/0",2.5,-4],[0,3,0.1,0,0],[0,3,7.2,-31,172,"rotate"],[1,[3,4,5],0.5,2,1.3,"scale"]]};
  for(const bindings of [{},{"b:1/0":{ref:0x10000001,alpha:true}},{"b:2/0":{ref:0x10000002,profile:Array(28).fill(0),layers:[-12,0,1,0]}}]){
    const expected=compileScene(mesh,draft,{game:true,bindings});
    const result=compileFiles(mesh,draft,bindings);
    assert.equal(result.shown,expected.shown);
    assert.equal(result.textured,expected.textured);
    assert.deepEqual([...result.files.keys()],["vertices.bin",...[...expected.cells.keys()].map(key=>key+".bin")]);
    assert.deepEqual(result.files.get("vertices.bin"),Buffer.from(expected.header));
    for(const [name,records] of expected.cells)assert.deepEqual(result.files.get(name+".bin"),Buffer.concat(records));
  }
});
