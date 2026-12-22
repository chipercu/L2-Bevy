import test from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import os from "node:os";
import {createHash} from "node:crypto";
import {initialTree,syncTree,treeInfo,location,swatch} from "./content-tree.mjs";
import {execFileSync} from "node:child_process";
const migrateContent=root=>JSON.parse(execFileSync(path.resolve(".local/editor-tools/asset-index.exe"),
  ["--migrate-content"],{cwd:root,env:{...process.env,PATH:""},windowsHide:true,stdio:"pipe"}));
import {libraryCatalog} from "./content-tree.mjs";
import {publishCollection} from "./content-tree.mjs";
import {registry} from "./content-tree.mjs";
import {storeLevels,levelFile} from "./texture-levels.mjs";

function fixture(t){
  const root=fs.mkdtempSync(path.join(os.tmpdir(),"content-tree-"));
  t.after(()=>fs.rmSync(root,{recursive:true,force:true}));
  const db=path.join(root,"content/.registry");
  const tex=Buffer.alloc(64,57);
  const digest=createHash("sha256").update(tex).digest("hex");
  storeLevels(path.join(db,"textures"),{digest,width:4,height:4,levels:1},tex);
  const a={kind:"texture",id:"1".repeat(16),file:"Textures/Town.utx",path:"Town.Road.Stone",
    links:[],dependencies:[],surface:{digest,width:4,height:4}};
  const b={kind:"material",id:"2".repeat(16),file:a.file,path:"Town.Road.Floor",
    links:[{path:a.path,targetId:a.id}],dependencies:[a.id]};
  const current=publishCollection(root,"test",[a,b],{});
  return {root,db,a,b,current};
}

test("named levels, immutable references, folder edits and stale requests",t=>{
  const {root,db,a,b,current}=fixture(t);
  const before=syncTree(root);
  const row=before.rows[0];
  assert.equal(row.dir,"Textures/Town/Road");
  assert.equal(row.name,"Stone");
  assert.equal(row.ext,".ktx2");
  assert.equal(swatch(root,row)[14],57);
  const req={id:a.id,dir:"Textures/Другая",name:"Камень",generation:before.generation};
  const next=syncTree(root,req);
  assert.throws(()=>syncTree(root,req),/изменился/);
  assert.deepEqual(syncTree(root),next);
  assert.deepEqual(libraryCatalog(root).registry.assets[1].dependencies,[a.id]);
  assert.equal(libraryCatalog(root).current,current);
  const name=path.join(root,"content",req.dir,req.name+row.ext);
  assert(fs.existsSync(name));
  assert(!fs.existsSync(path.join(root,"content",row.dir,row.name+row.ext)));
  fs.writeFileSync(name,"external edit");
  assert.throws(()=>syncTree(root,{...req,generation:next.generation,name:"x"}),/изменён/);
  assert.equal(fs.readFileSync(name,"utf8"),"external edit");
  assert.deepEqual(treeInfo(root),next);
  assert.equal(JSON.parse(fs.readFileSync(path.join(db,"registry.json"))).current,current);
  assert.equal(JSON.parse(fs.readFileSync(path.join(root,"content/Materials/Town/Road/Floor.material.json"))).id,b.id);
});

test("typed layout moves old files, keeps manual names and distinguishes USX and UTX exports",t=>{
  const {root,db,a,b}=fixture(t);
  const mesh={kind:"mesh",id:"3".repeat(16),file:"StaticMeshes/Town.usx",path:"Town.Road.Box",links:[],dependencies:[]};
  const other={...mesh,id:"4".repeat(16),file:a.file};
  const system={...a,id:"5".repeat(16),file:"SysTextures/UI.utx",path:"UI.Icon"};
  const embedded={...a,id:"6".repeat(16),file:mesh.file};
  publishCollection(root,"test",[a,b,mesh,other,system,embedded],{});
  const doc=syncTree(root);
  const row=id=>doc.rows.find(r=>r.id===id);
  assert.equal(row(other.id).dir,"StaticMeshes/Town/Road");
  assert.equal(row(other.id).name,"Box (UTX)");
  assert.equal(row(embedded.id).dir,"Textures/Town/Road");
  assert.equal(row(embedded.id).name,"Stone (USX)");
  assert.equal(row(system.id).dir,"Textures/UI");
  const manual=syncTree(root,{id:a.id,generation:doc.generation,dir:"Textures/Custom",name:"Stone"});
  const file=r=>path.join(root,"content",r.dir,r.name+r.ext);
  const old=manual.rows.find(r=>r.id===b.id);
  const dest=file(old);
  old.dir="Textures/Town/Road";
  fs.renameSync(dest,file(old));
  delete manual.layout;
  fs.writeFileSync(path.join(db,"tree.json"),JSON.stringify(manual));
  fs.writeFileSync(dest,"unmanaged");
  assert.throws(()=>initialTree(root),/уже есть/);
  assert(fs.existsSync(file(old)));
  assert.deepEqual(treeInfo(root),manual);
  fs.unlinkSync(dest);
  // Mid-commit rollback is exercised in l2-export::content::publish.
  assert(fs.existsSync(file(old)));
  assert(!fs.existsSync(dest));
  assert.deepEqual(treeInfo(root),manual);
  const moved=initialTree(root);
  assert(!fs.existsSync(file(old)));
  assert.equal(JSON.parse(fs.readFileSync(dest)).dependencies[0],a.id);
  assert.equal(moved.rows.find(r=>r.id===a.id).dir,"Textures/Custom");
  assert.equal(moved.rows.find(r=>r.id===b.id).sha,old.sha);
  assert.deepEqual(initialTree(root),moved);
  assert.deepEqual(syncTree(root),moved);
});

test("case-insensitive collisions, invalid names and unmanaged files",t=>{
  const {root,a,b}=fixture(t);
  const c={...a,id:"3".repeat(16),path:"Town.Road.STONE"};
  publishCollection(root,"test",[a,b,c],{});
  const doc=syncTree(root);
  assert.notEqual(doc.rows[0].name.toLowerCase(),doc.rows[2].name.toLowerCase());
  for(const name of ["..","aux","bad.","x:","NUL.txt","a/b","a\\b",".registry","a\n"])assert.throws(()=>location("Textures",name));
  for(const dir of ["Maps","../Textures","Textures/..","Textures//a",".registry","C:/other"])assert.throws(()=>location(dir,"test"));
  const target=path.join(root,"content/Textures", "own"+doc.rows[0].ext);
  fs.writeFileSync(target,"existing");
  assert.throws(()=>syncTree(root,{generation:doc.generation,id:a.id,dir:"Textures",name:"own"}));
  assert.equal(fs.readFileSync(target,"utf8"),"existing");
  assert.deepEqual(doc,treeInfo(root));
});

test("migration preserves history and BSP draft, keeps a separate backup, reruns safely",t=>{
  const {root,db,current}=fixture(t);
  const dir=path.join(root,"content");
  for(const f of fs.readdirSync(db))fs.renameSync(path.join(db,f),path.join(dir,f));
  fs.rmdirSync(db);
  const bsp=path.join(dir,"world/regions/17_22/bsp");
  fs.mkdirSync(bsp,{recursive:true});
  fs.writeFileSync(path.join(bsp,"draft.json"),"test");
  const conflict=path.join(dir,"Maps/17_22/BSP/draft.json");
  fs.mkdirSync(path.dirname(conflict),{recursive:true});
  fs.writeFileSync(conflict,"other");
  assert.throws(()=>migrateContent(root));
  assert.equal(fs.readFileSync(conflict,"utf8"),"other");
  assert.equal(fs.readFileSync(path.join(bsp,"draft.json"),"utf8"),"test");
  fs.unlinkSync(conflict);
  const result=migrateContent(root);
  assert.equal(result.current,current);
  assert.equal(result.assets,2);
  assert.equal(fs.readFileSync(path.join(dir,"Maps/17_22/BSP/draft.json"),"utf8"),"test");
  assert(fs.existsSync(path.join(result.backup,"registry.json")));
  assert.equal(migrateContent(root).migrated,false);
});

import {contentItems,findContent} from "../web/content-browser.mjs";
test("the project browser keeps package boundaries, type, aliases and references by ID",()=>{
  const model={id:"aa",kind:"mesh",path:"Town.A.Lamp",file:"Textures/Town.utx",classPath:"Engine.StaticMesh",dependencies:["bb"]};
  const mat={id:"bb",kind:"material",path:"City.G.Stone",file:"Textures/City.utx",classPath:"Engine.Shader",dependencies:[]};
  const pending=contentItems([{group:"model",assetId:"aa",name:model.path},{group:"material",node:mat,name:mat.path}],
    new Map([["aa",model],["bb",mat]]),{rows:[]});
  assert.deepEqual(pending.map(r=>r.dir),["Materials/City/G","StaticMeshes/Town/A"]);
  const rows=contentItems([{group:"model",assetId:"aa",name:model.path},{group:"material",node:mat,name:mat.path},
    {group:"source",catalogId:"id",name:"StaticMeshes/Town.usx"}],
    new Map([["aa",model],["bb",mat]]),{rows:[
      {id:"aa",dir:"StaticMeshes/Town/A",name:"Фонарь"},
      {id:"bb",dir:"Materials/City/G",name:"Stone"}
    ]});
  assert.equal(findContent(rows,{}).length,2);
  assert.equal(findContent(rows,{dir:"StaticMeshes/To"}).length,0);
  assert.equal(findContent(rows,{dir:"StaticMeshes/Town",query:"lamp ФОНАРЬ Town.utx"})[0].id,"aa");
  const [shader]=findContent(rows,{kind:"Shader"});
  assert.deepEqual(shader.used,["aa"]);
  assert.deepEqual(findContent(rows,{ids:new Set(shader.used)})[0].deps,["bb"]);
  assert.equal(findContent(rows,{group:"source",query:"Town"}).length,1);
});

test("editor restart restores moved names without changing imports and prevents a second file taking the same name",async t=>{
  const restart=(await import("./editor-fixture.mjs")).editorFixture(t);
  const {root,a,current}=fixture(t);
  const duplicate={...a,id:"4".repeat(16),path:"Town.Test.Brick"};
  publishCollection(root,"extra",[duplicate],{});
  const rev=libraryCatalog(root).current;
  assert.notEqual(rev,current);
  const origin=await restart(root),url=origin+"/asset-compiler/";
  const {token}=await (await fetch(url+"status")).json();
  const save=payload=>fetch(url+"content",{method:"POST",body:JSON.stringify(payload),
    headers:{origin,"content-type":"application/json","x-l2-token":token}});
  const before=await (await fetch(url+"content.json")).json();
  const change={action:"move",id:a.id,dir:"Textures/Town/NewGroup",name:"Walk",generation:before.generation};
  const res=await save(change);
  assert.equal(res.status,200);
  const doc=await res.json();
  assert.equal((await save(change)).status,409);
  assert.equal((await save({...change,id:duplicate.id,generation:doc.generation})).status,409);
  await restart(root);
  const restored=await (await fetch(url+"content.json")).json();
  assert.equal(restored.rows.find(r=>r.id===a.id).name,"Walk");
  assert.equal(restored.current,rev);
  const full=url+"texture/"+a.id+"/";
  assert.equal((await fetch(full+"0".repeat(64))).status,409);
  const raw=await (await fetch(full+a.surface.digest)).arrayBuffer();
  assert.deepEqual(Buffer.from(raw),Buffer.alloc(64,57));
  assert.equal((await fetch(url+"swatch/"+a.id)).status,200);
  assert.equal((await fetch(url+"swatch/"+duplicate.id+"?file=tree.json")).status,404);
});

import {materialApi} from "./editor-fixture.mjs";
import {library} from "./material-store.mjs";
import {fresh} from "../web/material-model.mjs";
import {animated} from "../web/material-graph.mjs";

test("only animation reachable from the selected material requires a time slider",()=>{
  const texture={classPath:"Engine.Texture",links:[]};
  const shader={classPath:"Engine.Shader",links:[{targetId:"input"}]};
  const nodes=new Map([["input",texture],["other",{classPath:"Engine.FadeColor"}]]);
  assert(!animated(texture,nodes));
  assert(!animated(shader,nodes));
  for(const name of ["TexPanner","FadeColor","TexOscillator"]){
    nodes.set("input",{classPath:"Engine."+name,links:[]});
    assert(animated(shader,nodes));
  }
  nodes.set("input",shader);
  assert(!animated(shader,nodes));
});

test("edit Content in place, honor slot overrides, reject stale input and restore the named file",async t=>{
  const {root,a,b}=fixture(t);
  b.packageHash="a".repeat(64);b.ref=12;
  const mesh={kind:"mesh",id:"5".repeat(16),path:"Town.Lamp",file:"StaticMeshes/Town.usx",
    links:[{slot:1,targetId:b.id,path:b.path},{slot:2,targetId:b.id,path:b.path}],dependencies:[b.id]};
  const rev=publishCollection(root,"test",[a,b,mesh],{});
  const tree=syncTree(root),row=tree.rows.find(r=>r.id===b.id);
  const file=path.join(root,"content",row.dir,row.name+row.ext),original=fs.readFileSync(file);
  const graph=fresh("Floor");graph.sourceId=b.id;graph.size=256;
  const source={id:b.id,hash:b.packageHash,ref:12};
  const payload={source,graph,id:b.id,revision:0};
  async function post(route,data){
    const req={action:route,json:true,bytes:Buffer.from(JSON.stringify(data))};
    return materialApi(root)(req,(status,data)=>({status,data}));
  }
  const bad=await post("save",{...payload,source:{...source,hash:"0".repeat(64)}});
  assert.equal(bad.status,422);
  const res=await post("save",payload);
  assert.equal(res.status,200,res.data.error);
  assert.deepEqual(JSON.parse(fs.readFileSync(file)).edit.graph,graph);
  assert.equal(res.data.targets["m:"+mesh.id+":1"].id,b.id);
  assert.equal(treeInfo(root).rows.length,3);
  assert.equal(libraryCatalog(root).revision,rev);
  assert.equal(library(root).materials.length,1);
  assert.equal((await post("save",payload)).status,409);
  const {materialFile}=await import("./content-tree.mjs");
  const model=()=>{
    const {targets}=JSON.parse(materialFile(root,"state",fs.readFileSync("scripts/terrain-reference.json")));
    return {overrides:Object.fromEntries(Object.entries(targets).map(([key,value])=>[key.split(":")[2],value]))};
  };
  assert.equal(model().overrides[2].id,b.id);
  const saved=await post("save",{...payload,revision:1});
  assert.equal(saved.status,200);
  assert.equal(library(root).materials.length,1);
  const copy=await post("save",{graph,id:null,revision:2});
  const slot="m:"+mesh.id+":1";
  const custom=copy.data.selected;
  assert.notEqual(custom,b.id);
  assert.equal((await post("assign",{id:custom,target:slot,revision:3})).status,200);
  assert.equal(model().overrides[1].id,custom);
  const current=fs.readFileSync(file);
  fs.writeFileSync(file,"outside change");
  assert.equal((await post("revert",{source,id:b.id,revision:4})).status,422);
  assert.equal(library(root).revision,4);
  fs.writeFileSync(file,current);
  const restored=await post("revert",{source,id:b.id,revision:4});
  assert.equal(restored.status,200,restored.data.error);
  assert.equal(model().overrides[1].id,custom);
  assert.equal(model().overrides[2],undefined);
  assert.deepEqual(fs.readFileSync(file),original);
});

test("catalog distinguishes damaged builds from missing builds and invalid snapshots",t=>{
  const {root,db,current}=fixture(t);
  const version=path.join(db,"versions",current+".json");
  const {build}=JSON.parse(fs.readFileSync(version));
  const file=path.join(root,"assets/registry",build+".json");
  fs.writeFileSync(file,"damaged");
  assert.throws(()=>libraryCatalog(root),/SHA-256/);
  fs.unlinkSync(file);
  assert.equal(libraryCatalog(root).revision,current);
  assert.throws(()=>libraryCatalog(root,"f".repeat(64)),/Нет такой версии/);
  fs.writeFileSync(version,"damaged");
  assert.throws(()=>libraryCatalog(root),/SHA-256/);
});

test("native import checks catalog payloads and a no-op refresh retains generation",t=>{
  const {root,db,a}=fixture(t);
  const file=levelFile(path.join(db,"textures"),a.surface);
  const bytes=fs.readFileSync(file);
  const sha256=createHash("sha256").update(bytes).digest("hex");
  const outputs=new Map([[a.id,{sha256,bytes:bytes.length,file:"textures/"+sha256+".ktx2"}]]);
  Object.assign(a,{classPath:"Engine.Texture",ref:1,packageHash:"b".repeat(64)});
  const revision=publishCollection(root,"test",[a],{},outputs);
  const first=syncTree(root);
  assert.deepEqual(syncTree(root),first);
  const packages=[{file:a.file,bytes:128,hash:a.packageHash,objects:[{...a,working:64,runtime:72}]}];
  const plan=()=>JSON.parse(registry(root,["--import-plan"],Buffer.from(JSON.stringify({revision,packages})))).total;
  assert.equal(plan().verified,1);
  fs.writeFileSync(file,"invalid");
  assert.equal(plan().repair,1);
  assert.equal(plan().working,64);
});
