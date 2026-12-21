// Offline bridge to the existing UNR and Content readers. No package parsing in WASM.
import fs from "node:fs";
import path from "node:path";
import {fileURLToPath} from "node:url";
import {exportFile} from "./export-temp.mjs";
import {execFileSync} from "node:child_process";
import {worldIndex} from "./world-content.mjs";
import {diffuseChain,textureArray} from "./terrain-mips.mjs";

const project=path.resolve(path.dirname(fileURLToPath(import.meta.url)),"..");
const maps=["17_22","17_23"];
const snapshot=path.join(project,"content/Maps/environment.json");
if(process.argv.includes("--import")){
  const {exportWorld}=await import("./export-world.mjs");
  exportWorld(project,{environmentOnly:true});
}
if(!fs.existsSync(snapshot))throw Error("Сначала выполните node scripts/export-world.mjs");
const doc=JSON.parse(fs.readFileSync(snapshot));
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
fs.mkdirSync(folder,{recursive:true});
for(const [name,data] of [["sky.ktx2",atlas],["lights.l2e",lights]]){
  const dest=path.join(folder,name);
  if(fs.existsSync(dest)&&fs.readFileSync(dest).equals(data))continue;
  exportFile(project,dest,data);
}
console.log("SkyLevel ·",atlas.length,"bytes ·",rows.length,"lights ·",lights.length,"bytes");
