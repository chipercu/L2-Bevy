import test from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import os from "node:os";
import {createHash} from "node:crypto";
import {syncTree,treeInfo,location,swatch} from "./content-tree.mjs";
import {migrateContent} from "./migrate-content.mjs";
import {libraryCatalog,publishCollection} from "./asset-library.mjs";
import {storeLevels} from "./texture-levels.mjs";

function fixture(t){
  const root=fs.mkdtempSync(path.join(os.tmpdir(),"content-tree-"));
  t.after(()=>fs.rmSync(root,{recursive:true,force:true}));
  const db=path.join(root,"content/.registry");
  const tex=Buffer.alloc(64,57);
  const digest=createHash("sha256").update(tex).digest("hex");
  storeLevels(path.join(db,"textures"),digest,tex);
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
  assert.equal(JSON.parse(fs.readFileSync(path.join(root,"content/Textures/Town/Road/Floor.material.json"))).id,b.id);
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
  const result=migrateContent(root);
  assert.equal(result.current,current);
  assert.equal(result.assets,2);
  assert.equal(fs.readFileSync(path.join(dir,"Maps/17_22/BSP/draft.json"),"utf8"),"test");
  assert(fs.existsSync(path.join(result.backup,"registry.json")));
  assert.equal(migrateContent(root).migrated,false);
});

import {contentItems,findContent} from "../web/content-browser.mjs";
test("the project browser keeps package boundaries, type, aliases and references by ID",()=>{
  const model={id:"aa",path:"Town.A.Lamp",file:"StaticMeshes/Town.usx",classPath:"Engine.StaticMesh",dependencies:["bb"]};
  const mat={id:"bb",path:"City.G.Stone",file:"Textures/City.utx",classPath:"Engine.Shader",dependencies:[]};
  const rows=contentItems([{group:"model",assetId:"aa",name:model.path},{group:"material",node:mat,name:mat.path},
    {group:"source",catalogId:"id",name:"StaticMeshes/Town.usx"}],
    new Map([["aa",model],["bb",mat]]),{rows:[
      {id:"aa",dir:"StaticMeshes/Town/A",name:"Фонарь"},
      {id:"bb",dir:"Textures/City/G",name:"Stone"}
    ]});
  assert.equal(findContent(rows,{}).length,2);
  assert.equal(findContent(rows,{dir:"StaticMeshes/To"}).length,0);
  assert.equal(findContent(rows,{dir:"StaticMeshes/Town",query:"lamp ФОНАРЬ Town.usx"})[0].id,"aa");
  const [shader]=findContent(rows,{kind:"Shader"});
  assert.deepEqual(shader.used,["aa"]);
  assert.deepEqual(findContent(rows,{ids:new Set(shader.used)})[0].deps,["bb"]);
  assert.equal(findContent(rows,{group:"source",query:"Town"}).length,1);
});

test("editor restart restores moved names without changing imports and prevents a second file taking the same name",async t=>{
  const {assetCompiler}=await import("./asset-tools.mjs");
  const {createServer}=await import("node:http");
  const {once}=await import("node:events");
  const {root,a,current}=fixture(t);
  const duplicate={...a,id:"4".repeat(16),path:"Town.Test.Brick"};
  publishCollection(root,"extra",[duplicate],{});
  const rev=libraryCatalog(root).current;
  assert.notEqual(rev,current);
  let handler;
  const server=createServer((req,res)=>handler(req,res));
  server.listen(0,"127.0.0.1");await once(server,"listening");
  t.after(()=>server.close());
  const port=server.address().port,origin="http://127.0.0.1:"+port;
  const url=origin+"/asset-compiler/";
  handler=assetCompiler(root,port);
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
  handler=assetCompiler(root,port);
  const restored=await (await fetch(url+"content.json")).json();
  assert.equal(restored.rows.find(r=>r.id===a.id).name,"Walk");
  assert.equal(restored.current,rev);
  assert.equal((await fetch(url+"swatch/"+a.id)).status,200);
  assert.equal((await fetch(url+"swatch/"+duplicate.id+"?file=tree.json")).status,404);
});
