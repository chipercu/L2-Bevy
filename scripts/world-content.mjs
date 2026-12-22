import {execFileSync} from "node:child_process";
import {fileURLToPath} from "node:url";

export function prepareBsp(op,fields){
  const exe=fileURLToPath(new URL("../.local/editor-tools/asset-index.exe",import.meta.url));
  return JSON.parse(execFileSync(exe,["--bsp-prepare"],{input:JSON.stringify({op,...fields}),windowsHide:true,maxBuffer:256*1024*1024}));
}
export function replayInput(mesh,moves){
  if(!Array.isArray(moves)||moves.length>512||JSON.stringify(moves).length>2*1024*1024)throw Error("Превышен лимит правок");
  const rotation=moves.map(row=>row?.[5]==="rotate"?row.slice(2,5).map(v=>{
    const r=v*Math.PI/180;
    return [Math.sin(r),Math.cos(r)];
  }):null);
  return {source:mesh.points,moves,rotation};
}

// The registry owns package paths. Never resolve by a short name or by
// the current folder of a renamed editor resource.
import {readFileSync,existsSync} from "node:fs";
import path from "node:path";
import {createHash} from "node:crypto";
import {levelFile,textureDir,decodeLevels} from "./texture-levels.mjs";
import {worldSources} from "./content-tree.mjs";

export const hash=b=>createHash("sha256").update(b).digest("hex");
export const config=JSON.parse(readFileSync(new URL("./terrain-reference.json",import.meta.url)));
export const terrainSlots=Object.entries(config).flatMap(([region,list])=>
  list.map(({ref,mask},i)=>({key:"t:"+region+":"+i,region,slot:i,ref,mask})));
export const validTerrainKey=key=>terrainSlots.some(row=>row.key===key);
export const bspSource=root=>path.join(root,"content/Maps/17_22/BSP/base/surfaces.json");
export function sourceCatalog(root){
  const file=bspSource(root);
  if(!existsSync(file))return;
  const {schema,checksum,catalog}=JSON.parse(readFileSync(file));
  if(schema!==1||!catalog||hash(JSON.stringify(catalog))!==checksum)throw Error("Повреждены поверхности BSP");
  return catalog;
}
export function uniquePaths(assets){
  const names=new Map();
  for(const a of assets)if(a.kind==="material"||a.kind==="texture"){
    const name=a.path.toLowerCase();
    names.set(name,names.has(name)?null:a);
  }
  return names;
}
let cached;
export function worldIndex(root,faces=sourceCatalog(root)??{}){
  const pointer=path.join(root,"content/.registry/registry.json");
  if(!existsSync(pointer))return;
  const {current}=JSON.parse(readFileSync(pointer));
  const wanted=new Set([...terrainSlots.flatMap(s=>[s.ref,s.mask]),...Object.values(faces).map(f=>f.name)].map(n=>n.toLowerCase()));
  if(cached?.root===root&&cached.current===current&&[...wanted].every(n=>cached.wanted.has(n)))return cached;
  const assets=worldSources(root,current);
  const all=new Map(assets.map(a=>[a.id,a])),lookup=uniquePaths(assets);
  const names=new Map(),byId=new Map(),files=new Map();
  function include(a){
    if(!a||byId.has(a.id))return;
    byId.set(a.id,a);
    for(const link of a.links)include(all.get(link.targetId));
    if(a.ir?.profile)for(const id of [a.ir.profile.image,a.ir.profile.opacity])include(all.get(id));
  }
  for(const n of wanted){
    const a=lookup.get(n);
    if(a===null)throw Error("Неоднозначное имя Content · "+n);
    if(a){names.set(n,a);include(a);}
  }
  function image(a){
    const t=a?.surface;
    if(a?.kind!=="texture"||!t||t.format==="G16")throw Error("Нет цветовой карты Content · "+(a?.path??""));
    const bytes=readFileSync(levelFile(textureDir(root),t));
    const levels=decodeLevels(bytes,t);
    files.set(a.id,{sha256:hash(bytes)});
    return {bytes,levels};
  }
  return cached={root,current,wanted,names,byId,files,image};
}
