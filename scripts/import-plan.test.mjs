import {test} from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import {createHash} from "node:crypto";
import {readLevels,storeLevels,promoteLevels,levelFile} from "./texture-levels.mjs";

const sha=data=>createHash("sha256").update(data).digest("hex");
function temporary(t){
  const dir=fs.mkdtempSync(path.join(os.tmpdir(),"l2-stream-"));
  t.after(()=>fs.rmSync(dir,{recursive:true,force:true}));
  return dir;
}

export function measure(dir){
  const files=[];
  function visit(base){
    for(const ent of fs.readdirSync(path.join(dir,base),{withFileTypes:true})){
      const name=base+ent.name;
      if(ent.isDirectory())visit(name+"/");
      else if(ent.isFile())files.push([name,fs.statSync(path.join(dir,name)).size]);
      else throw Error("Неожиданный файл в пробной сборке");
    }
  }
  visit("");
  return files;
}

export function footprint(files){
  const out={glb:0,mesh:0,levels:0,ktx:0,other:0,total:0};
  for(const [file,n] of files){
    const key=file.endsWith(".glb")?"glb":file.endsWith(".l2m")?"mesh":
      file.endsWith(".ktx2")?(file.startsWith("content/")?"levels":"ktx"):/\.rgba(\.zst)?$/.test(file)?"levels":"other";
    out[key]+=n;
    out.total+=n;
  }
  return out;
}

test("trial counts both working encodings and game outputs, never writes into a stale project",async t=>{
  const dir=temporary(t);
  fs.writeFileSync(path.join(dir,"a.rgba.zst"),"12");
  fs.writeFileSync(path.join(dir,"b.rgba"),"123");
  fs.writeFileSync(path.join(dir,"c.glb"),"1234");
  fs.writeFileSync(path.join(dir,"d.l2m"),"12345");
  fs.writeFileSync(path.join(dir,"e.ktx2"),"123456");
  fs.writeFileSync(path.join(dir,"f.json"),"{}");
  assert.deepEqual(footprint(measure(dir)),{glb:4,mesh:5,levels:5,ktx:6,other:2,total:22});
  const {spawnSync}=await import("node:child_process");
  const stale=spawnSync(path.resolve(".local/editor-tools/asset-index.exe"),["--trial"],{cwd:dir,input:"{}",encoding:"utf8",windowsHide:true,env:{...process.env,L2_EDITOR_IMPORT_ROOT:dir}});
  assert.notEqual(stale.status,0);assert.match(stale.stderr,/Источник/);
  assert.equal(fs.readdirSync(dir).length,6);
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

test("plan and trial use stdio and leave no reports in the project",async t=>{
  const restart=(await import("./editor-fixture.mjs")).editorFixture(t,{PATH:process.env.SystemRoot+"\\System32"});
  const root=fs.realpathSync(temporary(t));
  fs.mkdirSync(path.join(root,".local/editor-tools"),{recursive:true});
  fs.copyFileSync(".local/editor-tools/asset-index.exe",path.join(root,".local/editor-tools/asset-index.exe"));
  fs.writeFileSync(path.join(root,".local/editor-settings.ini"),"[sources]\nroot="+root+"\n");
  const {clientFile}=await import("./client-sources.mjs");
  const fixture=clientFile("StaticMeshes/FX_E_S.usx");
  const header=Buffer.alloc(128);
  header.writeUInt32LE(0x9e2a83c1);header.writeUInt32LE(120,4);
  fs.mkdirSync(path.join(root,"StaticMeshes"));
  fs.writeFileSync(path.join(root,"StaticMeshes/A.usx"),header);
  const real=fixture&&fs.existsSync(fixture);
  if(real)fs.copyFileSync(fixture,path.join(root,"StaticMeshes/FX_E_S.usx"));
  const origin=await restart(root);
  const request=async (name,token)=>{
    const headers=token?{origin,"x-l2-token":token,"x-l2-source":encodeURIComponent(root)}:{};
    const res=await fetch(origin+"/asset-compiler/"+name,{headers,method:token?"POST":"GET"});
    return {code:res.status,body:await res.json()};
  };
  const {token}=(await request("status")).body;
  const materials=await request("materials");
  assert.equal(materials.code,200);
  assert.deepEqual(materials.body.targets,{});
  assert.ok(materials.body.terrainSlots.length>0);
  const packet=Buffer.from([1,0,0,0,1,0,0,0,255,0,0,255]);
  const upload=await fetch(origin+"/asset-compiler/materials/image",{method:"POST",headers:{origin,"x-l2-token":token,"content-type":"application/octet-stream"},body:packet});
  assert.equal(upload.status,200);
  assert.equal((await upload.json()).image,sha(packet));
  for(const kind of ["plan","trial"]){
    assert.equal((await request(kind,token)).code,202);
    if(kind==="plan")assert.equal((await request(kind,token)).code,409);
    let state;
    for(let i=0;i<300;i++){
      state=(await request("status")).body;
      if(state.state!=="running")break;
      await new Promise(resolve=>setTimeout(resolve,20));
    }
    if(kind==="trial"&&!real){assert.match(state.log,/нет моделей USX/);continue}
    assert.ok(state.state==="done"||kind==="trial"&&state.state==="partial",state.log);
    if(kind==="plan")assert.match(state.log,/План импорта/);
    const report=await request("plan-report");
    assert.equal(report.code,200);
    assert.equal(report.body.packages[0].file,"StaticMeshes/A.usx");
    if(kind==="trial"){assert.equal(report.body.trial.rows.length,1);assert.ok(report.body.trial.totals.models>0,JSON.stringify(report.body.trial.rows).slice(0,400));assert.equal(report.body.trial.totals.failed,0);assert(!fs.existsSync(path.join(root,"content/.registry/registry.json")));}
  }
  await restart(root);
  assert.equal((await request("plan-report")).code,404);
  assert(!fs.existsSync(path.join(root,"target")));
  assert(!fs.existsSync(path.join(root,"data")));
});
