import {prepareBsp} from "./world-content.mjs";

function gludinWalls(mesh,{nodes,polygons,positions}){
  const fragments=polygons.map(({ref,face,ids},i)=>({key:ref+"/"+face,points:ids.map(id=>positions[id]),plane:nodes[i].p}));
  return new Map(prepareBsp("walls",{points:mesh.points,faces:mesh.faces,fragments}));
}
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
  const textures=new Map(),graphs={nodes:[],roots:{}},images=new Map();
  fs.mkdirSync(path.join(root,"assets/textures"),{recursive:true});
  const clips=new Map((library(root).animations??[]).filter(c=>c.source?.length).map(c=>[c.entry,c]));
  const plan=prepareBsp("materials",{catalog,assets:Object.fromEntries(byId),clips:[...clips.keys()],
    names:Object.fromEntries([...names].map(([name,a])=>[name,a.id]))});
  graphs.roots=plan.roots;
  graphs.nodes=plan.nodes.map(id=>byId.get(id));
  for(const id of plan.images)images.set(id,world.image(byId.get(id)));
  for(const [key,id] of Object.entries(plan.content))catalog[key].content=id;
  for(const job of plan.jobs){
      const f=catalog[job.key],ref=f.material,a=byId.get(job.id),profile=a.ir?.profile,image=images.get(job.image);
      let bytes=image?.bytes,program,binding,notes;
      if(job.mode==="water"){
        const mask=images.get(profile.opacity)?.levels[0].pixels;
        if(!mask?.length||!mask.every((v,i)=>i%4!==3||v===mask[3]))throw Error("Неоднородная маска воды");
        program={kind:profile.kind,motion:profile.motion,tint:[0.35,0.85,1,mask[3]/255]};
      }else if(job.mode==="graph"){
        const result=await compile(root,a,byId,files,clips,null,true);
        const b=result.binding;
        if(!b||b.uvChannel||b.secondaryUV!=null||b.maskUV!=null)
          throw Error("Граф BSP · "+f.name+" · "+(result.message??result.reason??"UV"));
        bytes=result.generated?overrideImage(root,b.digest):image?.bytes;
        if(!bytes||checksum(bytes)!==b.digest)throw Error("Нет карты BSP · "+f.name);
        // Map-local imports are negative. Use a stable draw key per source
        // and reject a collision with an explicit override at compilation.
        if(ref>=0||ref< -65535)throw Error("Недопустимая ссылка BSP");
        binding={...b,ref:job.draw,size:bytes.readUInt32LE(20)};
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
  for(const key of Object.keys(plan.content)){
    const f=catalog[key],t=textures.get(f.material);
    f.size=t.size;
    if(t.program)f.program=t.program;
    if(t.binding)f.defaultBinding=t.binding;
  }
  return {catalog,textures,graphs,revision:world.current};
}
