import {test} from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import {analyze,summary} from "./import-plan.mjs";

const library={revision:null,entries:new Map()};
const texture={kind:"texture",classPath:"Engine.Texture",ref:1,path:"A.Wood",working:16,runtime:20};
const pack=(name,obj,imports=[])=>({file:name,bytes:500,hash:"a",objects:[obj],other:0,imports});
const a=pack("Textures/A.utx",texture);
const b=pack("StaticMeshes/B.usx",{kind:"mesh",path:"B.Log",ref:1,classPath:"Engine.StaticMesh"},
  [["a.WOOD","Engine.Texture"]]);

import {createHash} from "node:crypto";
import {openRanges} from "./package-ranges.mjs";
import {readLevels,storeLevels,promoteLevels,levelFile} from "./texture-levels.mjs";

test("external palette participates in source invalidation",()=>{
  const path="C.Palettes.P1",file="Textures/C.utx";
  const image={...a,objects:[{...texture,palette:path}]},source={file,hash:"v1",objects:[],bytes:100};
  const old={...texture,file:a.file,hash:a.hash,state:"verified",palette:{file,path,packageHash:"v1"}};
  const state={revision:null,entries:new Map([["a.wood",old]])};
  const read=packages=>analyze([image,...packages],state,1000).packages[0];
  assert.equal(read([source]).verified,1);
  assert.deepEqual(read([source]).dependencies,[file]);
  assert.equal(read([{...source,hash:"v2"}]).changed,1);
  assert.equal(read([]).issues[0].reason,"missing");
});

const sha=data=>createHash("sha256").update(data).digest("hex");
function temporary(t){
  const dir=fs.mkdtempSync(path.join(os.tmpdir(),"l2-stream-"));
  t.after(()=>fs.rmSync(dir,{recursive:true,force:true}));
  return dir;
}

import {groups,footprint,measure,trial} from "./import-trial.mjs";

test("trial takes transitive USX dependencies once and rejects invalid or repeated selections",()=>{
  const mesh={file:"StaticMeshes/A.usx",hash:sha("A"),bytes:256,mesh:1,dependencies:["Textures/W.utx"]};
  const mat={file:"Textures/W.utx",hash:sha("W"),bytes:200,dependencies:["SysTextures/Y.utx"]};
  const img={file:"SysTextures/Y.utx",hash:sha("Y"),bytes:200,dependencies:[mat.file]};
  const packages=[mat,img,mesh];
  assert.deepEqual(groups(packages,[]),[[mesh,mat,img]]);
  assert.deepEqual(groups(packages,[mesh.hash]),[[mesh,mat,img]]);
  assert.throws(()=>groups(packages,[mesh.hash,mesh.hash]));
  assert.throws(()=>groups(packages,[img.hash]));
  assert.throws(()=>groups(packages,[mesh.file]));
  assert.throws(()=>groups([mesh]));
  assert.throws(()=>groups([{...mesh,file:"StaticMeshes/../A.usx",dependencies:[]}]));
  assert.throws(()=>groups([mesh,{...mesh,file:"StaticMeshes/B.usx"},mat,img],[mesh.hash]));
});

test("automatic sample is stable with shuffled source rows, includes the largest graph and stays bounded",()=>{
  const packages=Array.from({length:50},(_,i)=>({file:"StaticMeshes/A"+i+".usx",
    hash:sha(String(i)),bytes:100+i,dependencies:i===1?["Textures/X.utx"]:[],mesh:1}));
  packages.push({file:"Textures/X.utx",bytes:900,dependencies:[],hash:sha("X")});
  const selected=groups(packages);
  assert.deepEqual(selected,groups(packages.slice().reverse()));
  assert.ok(selected.length<=16);
  assert.ok(selected.some(g=>g[0].file==="StaticMeshes/A1.usx"));
});

test("trial counts both working encodings and game outputs, never writes into a stale project",async t=>{
  const dir=temporary(t);
  fs.writeFileSync(path.join(dir,"a.rgba.zst"),"12");
  fs.writeFileSync(path.join(dir,"b.rgba"),"123");
  fs.writeFileSync(path.join(dir,"c.glb"),"1234");
  fs.writeFileSync(path.join(dir,"d.l2m"),"12345");
  fs.writeFileSync(path.join(dir,"e.ktx2"),"123456");
  fs.writeFileSync(path.join(dir,"f.json"),"{}");
  assert.deepEqual(footprint(measure(dir)),{glb:4,mesh:5,levels:5,ktx:6,other:2,total:22});
  await assert.rejects(trial(dir,"old-source"),/источник/);
  assert.equal(fs.readdirSync(dir).length,6);
});

test("ranged reads validate block boundaries, sizes and changed data",t=>{
  const file=path.join(temporary(t),"sample.utx");
  const block=1024*1024,data=Buffer.alloc(block*2+33);
  data.writeUInt32LE(0x9e2a83c1);
  data.fill(32,block-4,block+7);
  fs.writeFileSync(file,data);
  const source=openRanges(file,"sample.utx",data.length);
  try{
    assert.equal(source.hash,sha(data));
    assert.deepEqual(source.read(block-7,16),data.subarray(block-7,block+9));
    assert.throws(()=>source.read(-1,1));
    assert.throws(()=>source.read(data.length,1));
    const fd=fs.openSync(file,"r+");
    try{fs.writeSync(fd,Buffer.from([1]),0,1,block*2);}
    finally{fs.closeSync(fd);}
    assert.throws(()=>source.read(block*2,1),/Изменился/);
  }finally{source.close();}
});

test("scoped IDs separate duplicate names without choosing an ambiguous typed import",()=>{
  const d={...texture,id:"01",scoped:"02"};
  const e={...d,ref:2,scoped:"03"};
  const report=analyze([{...a,objects:[d,e]},b],library,1024);
  assert.equal(report.total.qualified,2);
  assert.equal(report.total.conflict,0);
  assert.equal(report.packages[1].issues[0].reason,"ambiguous");
  const bad=analyze([{...a,objects:[d,d]}],library,1024);
  assert.equal(bad.total.conflict,2);
});

test("lossless working levels support staging, duplicate inputs, corruption and legacy RGBA",t=>{
  const dir=temporary(t),stage=path.join(dir,"stage"),dest=path.join(dir,"dest");
  const data=Buffer.alloc(65536,147),id=sha(data);
  const s={digest:id,width:128,height:128,levels:1};
  storeLevels(stage,s,data);
  promoteLevels(stage,dest,s);
  const file=levelFile(dest,s);
  assert.ok(file.endsWith(".ktx2")&&fs.statSync(file).size<data.length);
  assert.deepEqual(readLevels(dest,s),data);
  promoteLevels(stage,dest,s);
  fs.writeFileSync(file,Buffer.alloc(5));
  assert.throws(()=>readLevels(dest,s));
  fs.writeFileSync(path.join(stage,id+".rgba"),data);
  assert.deepEqual(readLevels(stage,s),data);
  storeLevels(stage,s,data);
  assert.deepEqual(readLevels(stage,s),data);
  assert.throws(()=>storeLevels(stage,s,Buffer.alloc(12)));
});

test("inventory counts each export once and propagates unresolved typed dependencies through cycles",()=>{
  const bad={...a,imports:[["B.Log","Engine.StaticMesh"],["C.Bad","Engine.Texture"]]};
  const result=analyze([bad,b],library,10);
  assert.equal(result.total.working,16);
  assert.equal(result.total.runtime,20);
  assert.equal(result.issues,1);
  assert.equal(result.review,2);
  assert.deepEqual(result.packages[1].dependencies,[a.file]);
  assert.match(summary(result),/превышают свободное место/);
  const wrong=analyze([a,{...b,imports:[["A.Wood","Engine.Shader"]]}],library,1000);
  assert.equal(wrong.packages[1].issues[0].reason,"class");
});

test("inventory keeps duplicate package identities and unreadable inputs out of direct matches",()=>{
  const result=analyze([a,{...a,file:"SysTextures/a.utx"},b,{file:"Z.utx",error:"bad",bytes:10}],library,200);
  assert.equal(result.total.conflict,2);
  assert.equal(result.packages[2].issues[0].reason,"ambiguous");
  assert.equal(result.unreadable,1);
  assert.equal(result.review,4);
});

test("only a verified output with matching package identity avoids the working estimate",()=>{
  const prev={file:a.file,ref:1,hash:a.hash,classPath:texture.classPath,state:"verified"};
  const run=()=>analyze([a,b],{entries:new Map([["a.wood",prev]])},100);
  assert.equal(run().total.working,0);
  prev.hash="different";
  assert.equal(run().total.working,16);
  assert.equal(run().recheck,2);
  prev.hash=a.hash;
  prev.state="repair";
  assert.equal(run().total.repair,1);
  assert.equal(run().total.working,16);
  const report=analyze([{...a,bytes:64*1024*1024+1,objects:[{...texture,problem:"unknown format"}]}],library,10);
  assert.equal(report.total.working,0);
  assert.equal(report.total.unsupported,1);
  assert.equal(report.large,1);
});

test("USX estimate includes transitive dependencies once, even with cycles and other same-name classes",()=>{
  const mat={kind:"material",path:"C.Pine",classPath:"Engine.Shader",ref:1};
  const c=pack("Textures/C.utx",mat,[["a.wood","Engine.Texture"]]);
  const mesh={...b,imports:[["C.Pine","Engine.Shader"]]};
  const maps={...a,objects:[texture,{...mat,path:texture.path,ref:2}],imports:[["B.Log","Engine.StaticMesh"]]};
  const other=pack("Textures/D.utx",{...texture,path:"D.Wood"});
  const report=analyze([mesh,maps,c,other],library,1024);
  assert.equal(report.meshes.count,3);
  assert.equal(report.meshes.working,16);
  assert.equal(report.total.working,32);
  assert.equal(report.meshes.review,3);
  assert.equal(report.packages[1].issues[0].count,2);
  assert.equal(report.packages[2].issues.length,0);
  assert.equal(report.packages[2].meshScope,true);
  assert.equal(report.packages[3].meshScope,undefined);
});

test("plan and trial use stdio and leave no reports in the project",async t=>{
  const restart=(await import("./editor-fixture.mjs")).editorFixture(t);
  const root=fs.realpathSync(temporary(t));
  fs.mkdirSync(path.join(root,".local/editor-tools"),{recursive:true});
  fs.copyFileSync(".local/editor-tools/asset-index.exe",path.join(root,".local/editor-tools/asset-index.exe"));
  fs.writeFileSync(path.join(root,".local/editor-settings.ini"),"[sources]\nroot="+root+"\n");
  const scripts=path.join(root,"scripts");
  fs.mkdirSync(scripts);
  fs.writeFileSync(path.join(scripts,"plan-import.mjs"),'console.error("Проверка");setTimeout(()=>console.log(JSON.stringify({packages:[{file:"A.usx"}]})),300);');
  fs.writeFileSync(path.join(scripts,"import-trial.mjs"),
    'import fs from "node:fs";const plan=JSON.parse(fs.readFileSync(0,"utf8"));console.log(JSON.stringify({rows:plan.packages}));process.exitCode=2;');
  const origin=await restart(root);
  const request=async (name,token)=>{
    const headers=token?{origin,"x-l2-token":token,"x-l2-source":encodeURIComponent(root)}:{};
    const res=await fetch(origin+"/asset-compiler/"+name,{headers,method:token?"POST":"GET"});
    return {code:res.status,body:await res.json()};
  };
  const {token}=(await request("status")).body;
  for(const kind of ["plan","trial"]){
    assert.equal((await request(kind,token)).code,202);
    if(kind==="plan")assert.equal((await request(kind,token)).code,409);
    let state;
    for(let i=0;i<300;i++){
      state=(await request("status")).body;
      if(state.state!=="running")break;
      await new Promise(resolve=>setTimeout(resolve,20));
    }
    assert.equal(state.state,kind==="plan"?"done":"partial",state.log);
    if(kind==="plan")assert.match(state.log,/Проверка/);
    const report=await request("plan-report");
    assert.equal(report.code,200);
    assert.equal(report.body.packages[0].file,"A.usx");
    if(kind==="trial")assert.deepEqual(report.body.trial.rows,report.body.packages);
  }
  await restart(root);
  assert.equal((await request("plan-report")).code,404);
  assert(!fs.existsSync(path.join(root,"target")));
  assert(!fs.existsSync(path.join(root,"data")));
});
