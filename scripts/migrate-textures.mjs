// Offline conversion of the package library. Prepare and verify an independent
// tree on the project volume. A later switch keeps the previous directories.
import fs from "node:fs";
import path from "node:path";
import {createHash,randomUUID} from "node:crypto";
import {pathToFileURL} from "node:url";
import {fork} from "node:child_process";
import {levelFile,legacyLevels,decodeLevels,storeInputImage,workingKtx} from "./texture-levels.mjs";
import {location} from "./content-tree.mjs";

const sha=b=>createHash("sha256").update(b).digest("hex");
function check(ok,msg="Данные изменились во время переноса"){if(!ok)throw Error(msg);}
function regular(file){
  check(fs.lstatSync(file).isFile(),file);
  return fs.readFileSync(file);
}
function checked(file,id){
  const b=regular(file);check(sha(b)===id,file);return b;
}
function write(file,data){fs.writeFileSync(file,JSON.stringify(data),{flag:"wx"});}
function folder(base,parts,create=false){
  for(const part of parts){
    base=path.join(base,part);
    if(create&&!fs.existsSync(base))fs.mkdirSync(base,{recursive:true});
    check(fs.lstatSync(base).isDirectory(),base);
  }
  return base;
}
function state(root){
  const content=folder(root,["content"]),db=folder(content,[".registry"]);
  const pointer=regular(path.join(db,"registry.json")),manifest=regular(path.join(db,"tree.json"));
  const {current}=JSON.parse(pointer),tree=JSON.parse(manifest);
  check(/^[0-9a-f]{64}$/.test(current)&&tree.current===current);
  return {db,content,current,tree,inventory:sha(pointer)+sha(manifest)};
}
function target(base,r,create){
  location(r.dir,r.name);
  check([".glb",".object.json",".anim.json",".material.json",".texture.json",".rgba",".rgba.zst",".ktx2"].includes(r.ext));
  return path.join(folder(base,r.dir.split("/"),create),r.name+r.ext);
}
function free(root){const s=fs.statfsSync(root);return s.bavail*s.bsize;}
const raw=r=>[".rgba",".rgba.zst"].includes(r.ext);
const names=["Textures","SysTextures","StaticMeshes"];
const oldFile=(dir,id)=>path.join(dir,id+(fs.existsSync(path.join(dir,id+".rgba"))?".rgba":".rgba.zst"));

function prepare(root,stage,jobs){
  const {db,content,current,tree,inventory}=state(root);
  const version=JSON.parse(checked(path.join(folder(db,["versions"]),current+".json"),current));
  check(/^[a-f0-9]{64}$/.test(version.build));
  const manifest=JSON.parse(checked(path.join(folder(root,["assets","registry"]),version.build+".json"),version.build));
  const outputs=new Map(manifest.assets.map(o=>[o.id,o]));
  const assets=new Map(version.assets.map(a=>[a.id,a.surface]));
  const rows=Array.from({length:jobs},()=>[]),used=new Set(),digests=new Set();
  const files=new Set(),ready=new Set();
  let count=0,bytes=0;
  for(const row of tree.rows){
    if(!names.includes(row.dir.split("/")[0])){check(!raw(row));continue;}
    location(row.dir,row.name);
    check(/^[a-f0-9]{16}$/.test(row.id)&&/^[a-f0-9]{64}$/.test(row.sha));
    const name=row.dir+"/"+row.name;
    const ext=raw(row)?".ktx2":row.ext;
    const key=(name+ext).normalize().toLowerCase();
    check(!used.has(key),"Совпадение имён "+name);used.add(key);
    files.add(name+row.ext);
    let s,build,first;
    if(raw(row)){
      s=assets.get(row.id);build=outputs.get(row.id)?.sha256;
      check(s?.digest===row.digest&&s.width===row.width&&s.height===row.height&&/^[a-f0-9]{64}$/.test(build));
      const file=levelFile("",s);
      first=!ready.has(file);ready.add(file);digests.add(s.digest);
      bytes+=(first?2:1)*outputs.get(row.id).bytes;
    }
    rows[count++%jobs].push({row,s,build,first});
  }
  check(ready.size,"Нет старых текстур для переноса");
  check(free(root)>bytes+2*1024**3,"Недостаточно свободного места");
  const old=folder(db,["textures"]);
  for(const name of fs.readdirSync(old)){
    check(/^[0-9a-f]{64}\.rgba(\.zst)?$/.test(name)&&digests.has(name.slice(0,64)),"Сохраните архивный ресурс "+name);
  }
  // Do not move unmanaged files along with the named folders.
  const roots=names.filter(n=>fs.existsSync(path.join(content,n)));
  for(const n of roots){
    const dir=folder(content,[n]);
    for(const e of fs.readdirSync(dir,{recursive:true,withFileTypes:true})){
      if(e.isDirectory())continue;
      const relative=path.relative(content,path.join(e.parentPath,e.name)).split(path.sep).join("/");
      check(e.isFile()&&files.delete(relative),"Неучтённый файл "+relative);
    }
  }
  check(!files.size);
  const dbNew=folder(stage,["content",".registry"],true);
  folder(dbNew,["textures"],true);
  for(const n of roots)folder(stage,["content",n],true);
  const editor="material-editor";
  if(fs.existsSync(path.join(db,editor))){
    const src=folder(db,[editor]),dest=folder(dbNew,[editor],true);
    for(const name of fs.readdirSync(src)){
      const file=path.join(src,name);
      if(/^[0-9a-f]{64}\.rgba$/.test(name)){
        const packet=legacyLevels(file,name.slice(0,64));
        check(storeInputImage(dest,packet)===name.slice(0,64));
      }else{check(fs.lstatSync(file).isFile());fs.copyFileSync(file,path.join(dest,name),fs.constants.COPYFILE_EXCL);}
    }
    roots.push(".registry/"+editor);
  }
  for(const [i,group] of rows.entries())write(path.join(stage,"job-"+i+".json"),group);
  write(path.join(stage,"plan.json"),{current,inventory,jobs,roots,unique:ready.size});
}

function worker(root,stage,i){
  const list=JSON.parse(regular(path.join(stage,"job-"+i+".json")));
  const old=folder(root,["content",".registry","textures"]),dest=folder(stage,["content",".registry","textures"]);
  const runtime=folder(root,["assets","textures"]);
  let levels=0,count=0;
  for(const [n,{row,s,build,first}] of list.entries()){
    if(n%2500===0){check(free(root)>1024**3);console.log(i,n,list.length);}
    const src=target(path.join(root,"content"),row,false);
    let bytes=checked(src,row.sha);
    if(s){
      const pixels=legacyLevels(oldFile(old,s.digest),s.digest);
      check(sha(pixels)===s.digest&&sha(regular(oldFile(old,s.digest)))===row.sha);
      const output=path.join(runtime,build+".ktx2");
      bytes=fs.existsSync(output)?checked(output,build):workingKtx(old,s);
      check(sha(bytes)===build);
      let offset=0;
      for(const mip of decodeLevels(bytes,s).slice(0,s.levels)){
        check(pixels.subarray(offset,offset+mip.pixels.length).equals(mip.pixels),row.id);
        offset+=mip.pixels.length;levels++;
      }
      check(offset===pixels.length);
      if(first){
        const file=levelFile(dest,s);
        fs.writeFileSync(file,bytes,{flag:"wx"});checked(file,build);
      }
      row.ext=".ktx2";row.sha=build;row.levels=s.levels;count++;
    }
    const out=target(path.join(stage,"content"),row,true);
    fs.writeFileSync(out,bytes,{flag:"wx"});checked(out,row.sha);
  }
  write(path.join(stage,"done-"+i+".json"),{levels,count,rows:list.map(t=>t.row)});
}

export async function stageTextures(root,jobs=6){
  check(Number.isInteger(jobs)&&jobs>0&&jobs<=12);
  const stage=fs.mkdtempSync(path.join(folder(root,["temp"],true),"ktx-stage-"));
  console.log("KTX2",stage);
  prepare(root,stage,jobs);
  const done=await Promise.all(Array.from({length:jobs},(_,i)=>new Promise((resolve,reject)=>{
    const child=fork(new URL(import.meta.url),["--worker",path.basename(stage),String(i)],{cwd:root,windowsHide:true,execArgv:[]});
    child.once("error",reject);
    child.once("exit",code=>resolve(code));
  })));
  check(done.every(code=>code===0),"Ошибка переноса. Действующая версия сохранена");
  const plan=JSON.parse(regular(path.join(stage,"plan.json")));
  const {tree,inventory}=state(root);check(plan.inventory===inventory);
  let levels=0,count=0;
  const updates=new Map();
  for(let i=0;i<jobs;i++){
    const result=JSON.parse(regular(path.join(stage,"done-"+i+".json")));
    levels+=result.levels;count+=result.count;
    for(const row of result.rows)updates.set(row.id,row);
  }
  tree.rows=tree.rows.map(row=>updates.get(row.id)??row);
  tree.generation=randomUUID();
  check(!tree.rows.some(raw));
  write(path.join(stage,"content/.registry/tree.json"),tree);
  const report={...plan,levels,count,generation:tree.generation};
  write(path.join(stage,"ready.json"),report);
  console.log(JSON.stringify(report));return stage;
}

function stagePath(root,name){
  check(/^ktx-stage-[A-Za-z0-9]{6}$/.test(name));
  const parent=fs.existsSync(path.join(root,"temp",name))?"temp":"data";
  return folder(root,[parent,name]);
}

export function activateTextures(root,name){
  const stage=stagePath(root,name),report=JSON.parse(regular(path.join(stage,"ready.json")));
  const {content,inventory}=state(root);check(inventory===report.inventory);
  const allowed=new Set([...names,".registry/material-editor"]);
  const since=fs.statSync(path.join(stage,"plan.json")).mtimeMs;
  for(const dir of report.roots){
    check(allowed.has(dir));
    const src=folder(content,dir.split("/"));
    check(fs.statSync(src).mtimeMs<=since,"Каталог изменился. Подготовьте перенос заново.");
    for(const e of fs.readdirSync(src,{recursive:true,withFileTypes:true})){
      check((e.isDirectory()||e.isFile())&&fs.lstatSync(path.join(e.parentPath,e.name)).mtimeMs<=since,
        "Файл изменился. Подготовьте перенос заново · "+e.name);
    }
  }
  const paths=[...report.roots,".registry/textures",".registry/tree.json"];
  const backup=fs.mkdtempSync(path.join(folder(root,[".local","backups"],true),"ktx-backup-"));
  const undo=[];
  function move(from,to){
    check(!fs.existsSync(to)&&!fs.lstatSync(from).isSymbolicLink());
    fs.renameSync(from,to);undo.push([to,from]);
  }
  try{
    for(const item of paths){
      const src=path.join(content,item),old=path.join(backup,item);
      fs.mkdirSync(path.dirname(old),{recursive:true});
      move(src,old);move(path.join(stage,"content",item),src);
    }
    check(state(root).tree.generation===report.generation);
    write(path.join(backup,"migration.json"),{generation:report.generation});
  }catch(e){for(const [from,to] of undo.reverse())fs.renameSync(from,to);throw e;}
  // The two CLI steps share this directory until activation commits.
  if(path.dirname(stage)===path.join(root,"temp")){
    check(stagePath(root,name)===stage);
    fs.rmSync(stage,{recursive:true,maxRetries:3});
  }
  console.log("Резервная копия",backup);return backup;
}

if(process.argv[1]&&pathToFileURL(process.argv[1]).href===import.meta.url){
  const [mode,name,index]=process.argv.slice(2),root=process.cwd();
  if(mode==="--worker"&&/^\d+$/.test(index))worker(root,stagePath(root,name),Number(index));
  else if(mode==="--prepare")await stageTextures(root);
  else if(mode==="--activate")activateTextures(root,name);
  else throw Error("Укажите --prepare или --activate ktx-stage-XXXXXX");
}
