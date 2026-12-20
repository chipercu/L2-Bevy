// Offline rebuild. The optional data path is retained for checking the
// original import, never as a source of preview pixels.
import fs from "node:fs";
import path from "node:path";
import {fileURLToPath} from "node:url";
import {randomUUID} from "node:crypto";
import {worldIndex,config} from "./world-content.mjs";
import {terrainFiles} from "./terrain-world.mjs";
import {assignments,library,overrideImage} from "./material-store.mjs";

const project=path.resolve(path.dirname(fileURLToPath(import.meta.url)),"..");
const out=path.resolve(process.argv[3]||path.join(project,"assets"));
for(const [region,list] of Object.entries(config)){
  const file=path.resolve(process.argv[2]||path.join(project,"data"),"source/Maps",region,"terrain-layers.json");
  if(!fs.existsSync(file)&&!process.argv[2])continue;
  const layers=JSON.parse(fs.readFileSync(file))[0].layers.filter(x=>x?.Texture);
  if(layers.length!==list.length)throw Error("Layer count changed "+region);
  for(const [j,c] of list.entries()){
    const layer=layers[j];
    if(layer.Texture!==c.ref||layer.AlphaMap!==c.mask)throw Error("Layer order changed "+region);
    for(const [key,axis] of [["u","X"],["v","Y"]]){
      const planes=["XPlane","YPlane","ZPlane","WPlane"];
      if(!c[key].every((v,n)=>Math.abs(v-layer.TerrainMatrix[planes[n]][axis])<=1e-8))
        throw Error("Matrix changed "+region);
    }
  }
}
const world=worldIndex(project);
if(!world)throw Error("Импортируйте Content");
const jobs=terrainFiles(world,assignments(library(project)),id=>overrideImage(project,id),true);
for(const [rel,bytes] of jobs){
  const file=path.join(out,rel);
  if(fs.existsSync(file)&&fs.readFileSync(file).equals(bytes))continue;
  fs.mkdirSync(path.dirname(file),{recursive:true});
  const tmp=file+"."+randomUUID()+".tmp";
  fs.writeFileSync(tmp,bytes,{flag:"wx"});
  fs.renameSync(tmp,file);
}
console.log(jobs.size+" terrain files verified from Content");
