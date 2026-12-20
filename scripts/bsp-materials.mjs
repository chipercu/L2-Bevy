import {gludinWalls} from "./bsp-walls.mjs";
import {texture2D} from "./terrain-mips.mjs";
import {clientFile,clientRoot} from "./client-sources.mjs";
import fs from "node:fs";
import path from "node:path";
import {createHash} from "node:crypto";
import {spawnSync} from "node:child_process";
import {openPackage} from "../tools/l2-world-extractor/legacy/unreal-package.mjs";
import {coordinateTables,readModelTables} from "../tools/l2-world-extractor/legacy/bsp-model400.mjs";
import {buildEditableBsp} from "../tools/l2-world-extractor/legacy/bsp-export.mjs";
import {readTexture,rgba,png} from "../tools/l2-world-extractor/textures.mjs";

// The same Rust registry and material compiler serve mesh slots and BSP faces.
// A root marked @ is a material export, not a synthetic mesh or a file path.
function compilePackage(root,file,source,pkg,ids){
  const hash=createHash("sha256").update(source).digest("hex");
  const header=Buffer.from([file,hash,ids.map(id=>id+":@").join(";")].join("\t"));
  const word=n=>{const b=Buffer.alloc(4);b.writeUInt32LE(n);return b;};
  const input=Buffer.concat([word(header.length),header,word(pkg.data.length),pkg.data,word(0)]);
  const job=spawnSync(path.resolve(root,"data/editor-tools/asset-index.exe"),["--asset-graph"],
    {input,windowsHide:true,encoding:"utf8",timeout:60000,maxBuffer:33*1024*1024});
  if(job.status!==0)throw Error("Ошибка графа BSP · "+(job.error?.message??job.stderr?.slice(-200)));
  return JSON.parse(job.stdout).assets;
}

// Profiles are compiled from links and tags by Rust. Pixel checks are done
// while we still have the source mip data, never on a render frame.
function surface(pkg,node,nodes,ref){
  const profile=node?.ir?.profile;
  if(!profile)throw Error("Нет профиля поверхности");
  function local(id){
    const n=nodes.get(id);
    if(!n||n.kind!=="texture"||n.packageHash!==node.packageHash||n.file!==node.file)
      throw Error("Внешняя текстура");
    return pkg.exports[n.ref-1];
  }
  const {kind,motion}=profile;
  const image=local(profile.image);
  if(kind==="wavePreview"&&ref===-316){
    const {mips,f,palette}=readTexture(pkg,local(profile.opacity));
    const mask=rgba(mips[0],f,palette),alpha=mask[3];
    if(!mask.length||!mask.every((v,i)=>i%4!==3||v===alpha))throw Error("Неоднородная маска воды");
    // Preserve the editor water tint. Reflection needs an unconfirmed mask.
    return {image,program:{kind,motion,tint:[0.35,0.85,1,alpha/255]}};
  }
  if(!["tintAlpha","staticPanPreview","panAlpha"].includes(kind))throw Error("Нет профиля BSP");
  return {image,program:{kind,motion,tint:profile.tint}};
}

function diffuse(project,root,names) {
  const graphs={nodes:[],roots:{}};
  const textures=new Map();
  const dirs=[clientFile("Textures",root),clientFile("SysTextures",root)].filter(Boolean);
  const wanted=new Set([...names.keys()].map(n=>n.split(".")[0]));
  for(const dir of dirs) {
    if(!fs.existsSync(dir))continue;
    for(const file of fs.readdirSync(dir)){
      const {name,ext}=path.parse(file);
      if(ext.toLowerCase()!==".utx"||!wanted.has(name.toLowerCase()))continue;
      try {
        const host=clientFile(file,dir);
        const pkg=openPackage(host);
        const ids=pkg.exports.flatMap((e,i)=>names.has((name+"."+pkg.objectName(i+1)).toLowerCase())?[i+1]:[]);
        if(!ids.length)continue;
        const nodes=new Map();
        try{
          const relative=path.basename(dir)+"/"+file;
          const records=compilePackage(project,relative,fs.readFileSync(host),pkg,ids);
          for(const a of records){
            nodes.set(a.id,a);
            graphs.nodes.push(a);
            const ref=names.get(a.path.toLowerCase());
            if(ref!==undefined)graphs.roots[ref]=a.id;
          }
        }catch(error){console.warn("BSP graph",name,error.message);}
        for(const [i,e] of pkg.exports.entries()){
          const ref=names.get((name+"."+pkg.objectName(i+1)).toLowerCase());
          if(ref===undefined||textures.has(ref))continue;
          try {
            const cls=pkg.objectName(e.classRef);
            const node=nodes.get(graphs.roots[ref]);
            if(node&&node.ref!==i+1)throw Error("Другая привязка материала");
            if(cls!=="Engine.Texture"&&!node?.ir?.profile)continue;
            const {image,program}=cls==="Engine.Texture"?{image:e}:surface(pkg,node,nodes,ref);
            const {f,mips,palette}=readTexture(pkg,image);
            const m=mips[0];
            if(f===10||!m||m.w*m.h>4096**2)continue;
            const pixels=rgba(m,f,palette);
            let ktx,thumbnail;
            textures.set(ref,{program,size:[m.w,m.h],get bytes(){return thumbnail??=png(m.w,m.h,pixels);},
              game:()=>ktx??=texture2D([{w:m.w,h:m.h,pixels}])});
          }catch(err){console.warn("BSP texture",ref,err.message);}
        }
      }catch(err){console.warn("BSP package",name,err.message);}
    }
  }
  return {textures,graphs};
}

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

export function materials(root,mesh) {
  const client=clientRoot(root);
  const file=clientFile("Maps/17_22.unr",client);
  if(!file)throw Error("Выберите клиент в настройках редактора");
  const hash=createHash("sha256").update(fs.readFileSync(file)).digest("hex");
  if(hash!=="c6fb3504f369d07035e456f132d0e4c3923017824d771011d98cdc3bfbbad4b5")
    throw Error("Другая версия 17_22.unr");
  const pkg=openPackage(file);
  const brushes=new Map(buildEditableBsp(pkg,hash).brushes.map(b=>[b.ref,b]));
  const {frames:compiled,walls}=compiledFrames(pkg,brushes,mesh);
  const catalog={},names=new Map();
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
    names.set(name.toLowerCase(),material);
  }
  const {textures,graphs}=diffuse(root,client,names);
  for(const f of Object.values(catalog)){
    const t=textures.get(f.material);
    f.size=t?.size;
    if(t?.program)f.program=t.program;
  }
  return {catalog,textures,graphs};
}
