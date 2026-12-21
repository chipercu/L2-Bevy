// Source import only. All inputs come from the selected original client.
import fs from "node:fs";
import path from "node:path";
import {createHash} from "node:crypto";
import {pathToFileURL} from "node:url";
import {clientFile,clientRoot} from "./client-sources.mjs";
import {exportTemp} from "./export-temp.mjs";
import {openPackage} from "../tools/l2-world-extractor/legacy/unreal-package.mjs";
import {extractTerrainFromUnr} from "../tools/l2-world-extractor/legacy/height-from-unr.mjs";
import {lamps} from "./bsp-lightmaps.mjs";

const maps=["17_22","17_23"];
const digest=b=>createHash("sha256").update(b).digest("hex");
function level(client,name){
  const file=clientFile("Maps/"+name+".unr",client);
  if(!file)throw Error("Укажите источник карт в настройках редактора");
  return openPackage(file);
}
function fromClient(client){
  const sky=level(client,"SkyLevel");
  const names=sky.imports.map((_,i)=>sky.objectName(-1-i));
  if(!["L2_Skies.Shaders.Cloud_Final","L2_Skies.Shaders.StarField_Final02","L2_Skies.moon.Default_Moon"]
    .every(n=>names.includes(n)))throw Error("Неподдерживаемый набор неба");
  const rows=maps.flatMap(name=>lamps(level(client,name)));
  return {schema:1,maps,rows};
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
    const regions=fs.existsSync(placements)?JSON.parse(fs.readFileSync(placements)).regions:[];
    if(!environmentOnly)for(const id of maps){
      const unrFile=clientFile("Maps/"+id+".unr",client);
      if(!unrFile||!clientFile("Textures/T_"+id+".utx",client))throw Error("Нет исходников "+id);
      const result=extractTerrainFromUnr({unrFile,client});
      if(!result.ok)throw Error(result.error);
      const expected=regions.find(r=>r.id===id)?.heightHash;
      if(expected&&digest(result.bin)!==expected)throw Error("Высоты не соответствуют размещениям "+id);
      stage(id+"/Terrain/height.bin",result.bin);
    }
    const doc=fromClient(client);
    if(!doc.rows.length)throw Error("Нет данных освещения");
    stage("environment.json",JSON.stringify(doc)+"\n");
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
