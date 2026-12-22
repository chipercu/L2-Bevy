import fs from "node:fs";
import {execFileSync} from "node:child_process";
import path from "node:path";
import {createHash,randomUUID} from "node:crypto";
import {compileLights} from "../web/light-model.mjs";

const hash=data=>createHash("sha256").update(data).digest("hex");
const fail=(status,message)=>{throw Object.assign(Error(message),{status})};

// Bake against the actual output cells, after BSP and light overrides. Keep
// embedded KTX2 images out of the worker input.
export function bakeLights(project,lights,scene){
  if(scene.toString("ascii",0,8)!=="L2BSP001")throw Error("Ожидалась собранная сцена BSP");
  const start=12+scene.readUInt32LE(8);
  const end=start+4+scene.readUInt32LE(start);
  if(end>scene.length)throw Error("Неполная таблица ячеек BSP");
  return execFileSync(path.join(project,".local/editor-tools/asset-index.exe"),["--bake-lamps"],{
    input:Buffer.concat([lights,scene.subarray(start+4,end)]),windowsHide:true,maxBuffer:8*1024*1024
  });
}

export function lightStore(project,folder=path.join(project,"content/Maps/17_22")){
  const base=path.join(project,"assets/world/environment/lights.l2e");
  const file=path.join(folder,"Lighting/lights.json");
  function load(){
    if(!fs.existsSync(base))fail(404,"Подготовьте окружение карты");
    const bytes=fs.readFileSync(base),source=hash(bytes);
    const exists=fs.existsSync(file);
    const raw=exists?fs.readFileSync(file,"utf8"):"";
    const document=exists?JSON.parse(raw):{schema:1,source,changes:{}};
    if(document.schema!==1||document.source!==source)
      fail(409,"Изменился исходный набор света. Проверьте привязки в Lighting/lights.json");
    const data=compileLights(bytes,document.changes);
    return {bytes,data,changes:document.changes,revision:hash(source+raw),source};
  }
  function save({revision,changes}){
    // Read after receiving the complete request. No awaits between revision check and rename.
    const current=load();
    if(revision!==current.revision)fail(409,"Освещение изменено в другом окне. Обновите страницу");
    try{compileLights(current.bytes,changes)}catch(e){fail(400,e.message)}
    const raw=JSON.stringify({schema:1,source:current.source,changes})+"\n";
    fs.mkdirSync(path.dirname(file),{recursive:true});
    const tmp=file+"."+randomUUID()+".tmp";
    fs.writeFileSync(tmp,raw,{flag:"wx"});
    try{fs.renameSync(tmp,file)}finally{fs.rmSync(tmp,{force:true})}
    return {revision:hash(current.source+raw)};
  }
  return {load,save};
}
