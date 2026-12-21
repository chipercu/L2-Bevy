// Source import only. All inputs come from the selected original client.
import fs from "node:fs";
import path from "node:path";
import {createHash} from "node:crypto";
import {pathToFileURL} from "node:url";
import {clientFile,clientRoot} from "./client-sources.mjs";
import {exportTemp} from "./export-temp.mjs";
import {openPackage} from "../tools/l2-world-extractor/legacy/unreal-package.mjs";
import {execFileSync} from "node:child_process";

const maps=["17_22","17_23"];
const digest=b=>createHash("sha256").update(b).digest("hex");
function level(client,name){
  const file=clientFile("Maps/"+name+".unr",client);
  if(!file)throw Error("Укажите источник карт в настройках редактора");
  return openPackage(file).data;
}
// Only decoded package payloads enter the worker. It never receives client paths.
function run(root,args,packages,label){
  const worker=path.join(root,".local/editor-tools/asset-index.exe");
  if(!fs.existsSync(worker))throw Error("Сначала запустите scripts/build-asset-index.ps1");
  const input=[];
  for(const data of packages){
    if(!Buffer.isBuffer(data)||data.length<36||data.length>256*1024*1024)throw Error("Размер пакета · "+label);
    const header=Buffer.alloc(4);
    header.writeUInt32LE(data.length);
    input.push(header,data);
  }
  try{
    return execFileSync(worker,args,{
      input:Buffer.concat(input),maxBuffer:1024*1024,windowsHide:true,timeout:30000,stdio:"pipe"
    });
  }catch(e){
    throw Error("Ошибка экспорта · "+label+" · "+(e.stderr?.toString().trim()||e.message),{cause:e});
  }
}

export function exportHeight(root,id,map,texture){
  return run(root,["--export-height",id],[map,texture],"высоты "+id);
}

export function exportEnvironment(root,sky,levels){
  return run(root,["--export-environment"],[sky,...levels],"окружение");
}

export function levelLamps(root,map){
  return JSON.parse(run(root,["--level-lamps"],[map],"освещение BSP"));
}

export function exportWorld(root,{environmentOnly=false}={}){
  root=path.resolve(root);
  const client=clientRoot(root);
  if(!client)throw Error("Выберите оригинальный клиент в настройках редактора");
  const job=exportTemp(root,"world");
  const files=[];
  let rollbackFailed=false;
  function stage(name,data){
    const file=path.join(job.dir,"input"+files.length);
    fs.writeFileSync(file,data,{flag:"wx"});
    const dest=path.join(root,"content/Maps",name);
    files.push({file,dest,name});
  }
  try{
    const placements=path.join(root,"content/Maps/placements.json");
    const regions=!environmentOnly&&fs.existsSync(placements)?JSON.parse(fs.readFileSync(placements)).regions:[];
    const levels=maps.map(id=>level(client,id));
    if(!environmentOnly)for(const [index,id] of maps.entries()){
      const file=clientFile("Textures/T_"+id+".utx",client);
      if(!file)throw Error("Нет исходников "+id);
      const bin=exportHeight(root,id,levels[index],openPackage(file).data);
      const expected=regions.find(r=>r.id===id)?.heightHash;
      if(expected&&digest(bin)!==expected)throw Error("Высоты не соответствуют размещениям "+id);
      stage(id+"/Terrain/height.bin",bin);
    }
    stage("environment.json",exportEnvironment(root,level(client,"SkyLevel"),levels));
    if(clientRoot(root)!==client)throw Error("Источник изменился");
    const saved=[],added=[];
    try{
      for(const {file,dest} of files){
        for(let parent=path.dirname(dest);parent!==root;parent=path.dirname(parent)){
          if(parent===path.dirname(parent)||fs.lstatSync(parent,{throwIfNoEntry:false})?.isSymbolicLink())
            throw Error("Неверный каталог Content: "+parent);
        }
        fs.mkdirSync(path.dirname(dest),{recursive:true});
        if(fs.existsSync(dest)){
          if(!fs.lstatSync(dest).isFile())throw Error("Неверный путь "+dest);
          if(fs.readFileSync(dest).equals(fs.readFileSync(file)))continue;
          const backup=path.join(job.dir,"old"+saved.length);
          fs.renameSync(dest,backup);saved.push({backup,dest});
        }
        fs.renameSync(file,dest);added.push(dest);
      }
    }catch(e){
      try{
        for(const dest of added)fs.unlinkSync(dest);
        for(const {backup,dest} of saved)fs.renameSync(backup,dest);
      }catch(rollback){
        rollbackFailed=true;
        throw new AggregateError([e,rollback],"Не удалось вернуть исходники. Копии в "+job.dir);
      }
      throw e;
    }
    return files.map(f=>f.name);
  }finally{if(!rollbackFailed)job.close();}
}

if(process.argv[1]&&pathToFileURL(process.argv[1]).href===import.meta.url)
  console.log("Content",exportWorld(process.cwd()));
