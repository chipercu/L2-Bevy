import {gludinWalls} from "./bsp-walls.mjs";
import {bspSource,sourceCatalog,worldIndex,hash as checksum} from "./world-content.mjs";
import {compile} from "./mesh-materials.mjs";
import {library,overrideImage} from "./material-store.mjs";
import {clientFile,clientRoot} from "./client-sources.mjs";
import fs from "node:fs";
import path from "node:path";
import {createHash} from "node:crypto";
import {openPackage} from "../tools/l2-world-extractor/legacy/unreal-package.mjs";
import {coordinateTables,readModelTables} from "../tools/l2-world-extractor/legacy/bsp-model400.mjs";
import {buildEditableBsp} from "../tools/l2-world-extractor/legacy/bsp-export.mjs";
import {png} from "../tools/l2-world-extractor/textures.mjs";

// The compiled model stores the final world-space base and two texture
// axes. Some vectors were shared during compilation, so prefer this frame
// whenever the pinned map has an exact brush/polygon/material match.
function compiledFrames(pkg,brushes,mesh){
  const {data,positions,vectors}=coordinateTables(pkg);
  const matches=(ref,face,id)=>brushes.get(ref)?.polygons[face]?.materialRef===id;
  const model=readModelTables(data,positions,"Model400",matches);
  const {surfaces}=model;
  const frames=new Map();
  for(const {ref,face,base,word:compiledFlags,vectors:[,u,v]} of surfaces){
    const key=ref+"/"+face;
    if(frames.has(key))throw Error("Неоднозначная поверхность "+key);
    frames.set(key,{compiledFlags,origin:positions[base],axes:[vectors[u],vectors[v]]});
  }
  return {frames,walls:gludinWalls(mesh,model)};
}

// The pinned 17_22 brush replay uses translations only. Uncompiled polygons
// still need a world-space frame, including faces exposed by local edits.
export function brushFrame({Location,PrePivot},{base,textureU,textureV}){
  const origin=["x","y","z"].map((k,i)=>base[i]+(Location?.[k]-PrePivot?.[k]));
  if(!origin.every(Number.isFinite))throw Error("Нет преобразования кисти BSP");
  return {origin,axes:[textureU,textureV]};
}

function surfaceSource(root,mesh) {
  const saved=sourceCatalog(root);
  if(saved)return saved;
  const client=clientRoot(root);
  const file=clientFile("Maps/17_22.unr",client);
  if(!file)throw Error("Выберите клиент в настройках редактора");
  const hash=createHash("sha256").update(fs.readFileSync(file)).digest("hex");
  if(hash!=="c6fb3504f369d07035e456f132d0e4c3923017824d771011d98cdc3bfbbad4b5")
    throw Error("Другая версия 17_22.unr");
  const pkg=openPackage(file);
  const brushes=new Map(buildEditableBsp(pkg,hash).brushes.map(b=>[b.ref,b]));
  const {frames:compiled,walls}=compiledFrames(pkg,brushes,mesh);
  const catalog={};
  for(const [key,ids] of mesh.polygons){
    const face=mesh.faces[ids[0]];
    const b=brushes.get(face.brush);
    let polygon=b.polygons[face.polygon];
    if(!polygon&&key==="78/54"){
      const cap=fs.readFileSync(path.join(root,"docs/diagnostics/17_22-brush78-cap.txt"),"utf8").trim().split(/\s+/).map(Number);
      polygon={materialRef:cap[2],flags:cap[3],base:cap.slice(4,7),textureU:cap.slice(7,10),textureV:cap.slice(10)};
    }
    if(!polygon)throw Error("Нет исходной грани "+key);
    const {materialRef:material,flags}=polygon;
    if(face.material!==undefined&&material!==face.material)throw Error("Другая поверхность "+key);
    const name=pkg.objectName(material);
    const frame=compiled.get(key)??brushFrame(b.sourceProperties,polygon);
    catalog[key]={material,name,flags,...frame,wall:walls.get(key)};

  }
  const fileName=bspSource(root);
  fs.mkdirSync(path.dirname(fileName),{recursive:true});
  fs.writeFileSync(fileName,JSON.stringify({schema:1,checksum:checksum(JSON.stringify(catalog)),catalog}),{flag:"wx"});
  return catalog;
}

// UNR supplies the projection and geometry once. Content owns images, links
// and the editable source IDs. Keep a map-local ref for picking and UVs.
export async function materials(root,mesh){
  const catalog=surfaceSource(root,mesh);
  const world=worldIndex(root,catalog);
  if(!world)throw Error("Импортируйте библиотеку Content");
  const {names,byId,files}=world;
  const textures=new Map(),graphs={nodes:[],roots:{}},images=new Map(),visited=new Set();
  fs.mkdirSync(path.join(root,"content/.registry/mesh-materials"),{recursive:true});
  const clips=new Map((library(root).animations??[]).filter(c=>c.source?.length).map(c=>[c.entry,c]));
  function visit(a){
    if(!a||visited.has(a.id))return;
    visited.add(a.id);
    graphs.nodes.push(a);
    if(a.kind==="texture"&&a.surface?.format!=="G16")images.set(a.id,world.image(a));
    for(const link of a.links)visit(byId.get(link.targetId));
    if(a.ir?.profile)for(const id of [a.ir.profile.image,a.ir.profile.opacity])visit(byId.get(id));
  }
  for(const f of Object.values(catalog)){
    const ref=f.material,a=names.get(f.name.toLowerCase());
    if(!a)continue;
    f.content=a.id;
    graphs.roots[ref]=a.id;
    if(!textures.has(ref)){
      visit(a);
      const profile=a.ir?.profile;
      const image=images.get(a.id)??images.get(profile?.image??a.surface?.texture);
      let bytes=image?.bytes,program,binding,notes;
      if(profile?.kind==="wavePreview"&&ref===-316){
        const mask=images.get(profile.opacity)?.levels[0].pixels;
        if(!mask?.length||!mask.every((v,i)=>i%4!==3||v===mask[3]))throw Error("Неоднородная маска воды");
        program={kind:profile.kind,motion:profile.motion,tint:[0.35,0.85,1,mask[3]/255]};
      }else if(a.kind==="material"||clips.has(a.id)){
        const result=await compile(root,a,byId,files,clips,null,true);
        const b=result.binding;
        if(!b||b.uvChannel||b.secondaryUV!=null||b.maskUV!=null)
          throw Error("Граф BSP · "+f.name+" · "+(result.message??result.reason??"UV"));
        bytes=result.generated?overrideImage(root,b.digest):image?.bytes;
        if(!bytes||checksum(bytes)!==b.digest)throw Error("Нет карты BSP · "+f.name);
        // Map-local imports are negative. Use a stable draw key per source
        // and reject a collision with an explicit override at compilation.
        if(ref>=0||ref< -65535)throw Error("Недопустимая ссылка BSP");
        binding={...b,ref:0x1fffffff+ref,size:bytes.readUInt32LE(20)};
        notes=result.notes;
      }
      if(!bytes)throw Error("Не подготовлена текстура BSP · "+f.name);
      const size=[20,24].map(i=>(image?.bytes??bytes).readUInt32LE(i));
      let thumbnail;
      const entry={size,program,binding,notes,game:()=>bytes,get bytes(){
        const mip=image?.levels[0];
        if(!mip)throw Error("Нет миниатюры "+f.name);
        return thumbnail??=png(mip.w,mip.h,mip.pixels);
      }};
      textures.set(ref,entry);
      if(binding)textures.set(binding.ref,entry);
    }
    const t=textures.get(ref);
    f.size=t.size;
    if(t.program)f.program=t.program;
    if(t.binding)f.defaultBinding=t.binding;
  }
  return {catalog,textures,graphs,revision:world.current};
}
