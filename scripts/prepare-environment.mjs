// Offline bridge to the existing UNR and Content readers. No package parsing in WASM.
import fs from "node:fs";
import path from "node:path";
import {fileURLToPath} from "node:url";
import {exportFile} from "./export-temp.mjs";
import {execFileSync} from "node:child_process";
import {clientFile,clientRoot} from "./client-sources.mjs";
import {worldIndex} from "./world-content.mjs";
import {diffuseChain,textureArray} from "./terrain-mips.mjs";
import {openPackage} from "../tools/l2-world-extractor/legacy/unreal-package.mjs";
import {lamps} from "./bsp-lightmaps.mjs";

const project=path.resolve(path.dirname(fileURLToPath(import.meta.url)),"..");
const maps=["17_22","17_23"];
const source=clientRoot(project);
function level(name){
  const file=clientFile("Maps/"+name+".unr",source);
  if(!file)throw Error("Укажите источник карт в настройках редактора");
  return openPackage(file);
}
const snapshot=path.join(project,"content/Maps/environment.json");
function fromClient(){
  const sky=level("SkyLevel");
  const names=sky.imports.map((_,i)=>sky.objectName(-1-i));
  if(!["L2_Skies.Shaders.Cloud_Final","L2_Skies.Shaders.StarField_Final02","L2_Skies.moon.Default_Moon"]
    .every(n=>names.includes(n)))throw Error("Неподдерживаемый набор неба");
  const rows=maps.flatMap(name=>lamps(level(name)));
  return {schema:1,maps,rows};
}
const importing=process.argv.includes("--import")||!fs.existsSync(snapshot);
const doc=importing?fromClient():JSON.parse(fs.readFileSync(snapshot));
const {rows}=doc;
if(doc.schema!==1||JSON.stringify(doc.maps)!==JSON.stringify(maps)||!Array.isArray(rows)||
   !rows.length||rows.some(row=>typeof row!=="string"||row.split(" ").length!==11||
     row.split(" ").some(n=>!n||!Number.isFinite(Number(n)))))throw Error("Invalid Content environment");

const lights=execFileSync(path.join(project,".local/editor-tools/asset-index.exe"),["--environment"],
  {input:rows.join("\n"),windowsHide:true});
const sources=["Textures.WhiteCloud","Textures.Cloud_Final04","Textures.StarField_largeStar02","moon.Default_Moon"]
  .map(name=>({name:"L2_Skies."+name}));
const world=worldIndex(project,sources);
if(!world)throw Error("Импортируйте каталог Content");
const atlas=textureArray(512,sources.map(({name})=>{
  const item=world.names.get(name.toLowerCase());
  if(!item)throw Error("Не найдена текстура "+name);
  const mip=world.image(item).levels.find(m=>m.w===512&&m.h===512);
  if(!mip)throw Error("Нет уровня 512 × 512 для "+name);
  return diffuseChain([mip]);
}),true);

const folder=path.join(project,"assets/world/environment");
if(importing){
  fs.mkdirSync(path.dirname(snapshot),{recursive:true});
  exportFile(project,snapshot,JSON.stringify(doc)+"\n");
}
fs.mkdirSync(folder,{recursive:true});
for(const [name,data] of [["sky.ktx2",atlas],["lights.l2e",lights]]){
  const dest=path.join(folder,name);
  if(fs.existsSync(dest)&&fs.readFileSync(dest).equals(data))continue;
  exportFile(project,dest,data);
}
console.log("SkyLevel ·",atlas.length,"bytes ·",rows.length,"lights ·",lights.length,"bytes");
