// Offline bridge to the existing UNR and Content readers. No package parsing in WASM.
import fs from "node:fs";
import path from "node:path";
import {fileURLToPath} from "node:url";
import {randomUUID} from "node:crypto";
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
const sky=level("SkyLevel");
const names=sky.imports.map((_,i)=>sky.objectName(-1-i));
if(!["L2_Skies.Shaders.Cloud_Final","L2_Skies.Shaders.StarField_Final02","L2_Skies.moon.Default_Moon"]
  .every(n=>names.includes(n)))throw Error("Неподдерживаемый набор неба");
const rows=maps.flatMap(name=>lamps(level(name)));
const lights=execFileSync(path.join(project,"data/editor-tools/asset-index.exe"),["--environment"],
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
fs.mkdirSync(folder,{recursive:true});
for(const [name,data] of [["sky.ktx2",atlas],["lights.l2e",lights]]){
  const dest=path.join(folder,name);
  if(fs.existsSync(dest)&&fs.readFileSync(dest).equals(data))continue;
  const temp=dest+"."+randomUUID()+".tmp";
  fs.writeFileSync(temp,data,{flag:"wx"});
  fs.renameSync(temp,dest);
}
console.log("SkyLevel ·",atlas.length,"bytes ·",rows.length,"lights ·",lights.length,"bytes");
