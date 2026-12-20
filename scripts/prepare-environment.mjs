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
import {readExportObject} from "../tools/l2-world-extractor/legacy/unreal-props.mjs";
import {readLevelActors} from "../tools/l2-world-extractor/legacy/bsp-level.mjs";

const project=path.resolve(path.dirname(fileURLToPath(import.meta.url)),"..");
const maps=["17_22","17_23"];
const source=clientRoot(project);
function level(name){
  const file=clientFile("Maps/"+name+".unr",source);
  if(!file)throw Error("Укажите источник карт в настройках редактора");
  return openPackage(file);
}
function lamps(pkg){
  const level=pkg.exports.findIndex(a=>pkg.objectName(a.classRef)==="Engine.Level")+1;
  const actors=readLevelActors(pkg,level).actorRefs.map(r=>pkg.exports[r-1])
    .filter(a=>["Engine.ZoneInfo","Engine.Light"].includes(pkg.objectName(a.classRef)))
    .map(a=>readExportObject(pkg,a));
  if(actors.some(a=>a.error))throw Error("Некорректные свойства освещения");
  const zones=new Map(actors.filter(a=>a.shortClass==="ZoneInfo").map(a=>[a.name,a.props]));
  return actors.filter(a=>a.shortClass==="Light").map(({props:p})=>{
    const z=zones.get(p.Region?.Zone);
    if(!z||z.Region?.ZoneNumber!==p.Region?.ZoneNumber)throw Error("Неизвестная зона источника света");
    const {x,y,z:height}=p.Location;
    // Light.uc defaults. Preserve LT_None, backdrop and corona metadata.
    return [x,y,height,p.LightRadius??64,p.LightBrightness??64,p.LightHue??0,
      p.LightSaturation??255,p.LightType??1,p.Region.ZoneNumber,z.AmbientBrightness??0,+!!p.bCorona].join(" ");
  });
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
