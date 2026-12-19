import {texture2D} from "./terrain-mips.mjs";
import {clientFile,clientRoot} from "./client-sources.mjs";
import fs from "node:fs";
import path from "node:path";
import {createHash} from "node:crypto";
import {openPackage,readProperties} from "../tools/l2-world-extractor/legacy/unreal-package.mjs";
import {coordinateTables,readModelTables} from "../tools/l2-world-extractor/legacy/bsp-model400.mjs";
import {buildEditableBsp} from "../tools/l2-world-extractor/legacy/bsp-export.mjs";
import {readTexture,rgba,png} from "../tools/l2-world-extractor/textures.mjs";

// One verified diffuse input and uniform opacity for a static water preview.
// No inference about the operation order or animated texture transforms.
function waterPreview(pkg,shader){
  function link(object,property,name,cls){
    let index;
    pkg.offset=object.dataOffset;
    readProperties(pkg,(key,start,size,type)=>{
      if(key===property&&type===5){
        pkg.offset=start;
        index=pkg.compact();
      }
    });
    const e=pkg.exports[index-1];
    if(!e||pkg.objectName(index)!==name||pkg.objectName(e.classRef)!==cls)
      throw Error("Unknown water input "+property);
    return e;
  }
  const diffuse=link(shader,"Diffuse","WaterSurfaceShaderSet.reflection","Engine.Combiner");
  const layer=link(diffuse,"Material1","WaterSurfaceShaderSet.TexOscillator0","Engine.TexOscillator");
  const mask=link(shader,"Opacity","WaterSurfaceSet.base1","Engine.Texture");
  const {mips,f,palette}=readTexture(pkg,mask);
  if(mips[0].w!==8||mips[0].h!==8||!rgba(mips[0],f,palette).every((v,i)=>i%4!==3||v===150))
    throw Error("Unknown water opacity");
  return link(layer,"Material","WaterSurfaceSet.ocean011","Engine.Texture");
}

function diffuse(root,names) {
  const textures=new Map();
  const dirs=[clientFile("Textures",root),clientFile("SysTextures",root)].filter(Boolean);
  const wanted=new Set([...names.keys()].map(n=>n.split(".")[0]));
  for(const dir of dirs) {
    if(!fs.existsSync(dir))continue;
    for(const file of fs.readdirSync(dir)){
      const {name,ext}=path.parse(file);
      if(ext.toLowerCase()!==".utx"||!wanted.has(name.toLowerCase()))continue;
      try {
        const pkg=openPackage(clientFile(file,dir));
        for(const [i,e] of pkg.exports.entries()){
          const ref=names.get((name+"."+pkg.objectName(i+1)).toLowerCase());
          if(ref===undefined||textures.has(ref))continue;
          try {
            const cls=pkg.objectName(e.classRef);
            const water=ref===-316&&cls==="Engine.Shader";
            if(!water&&cls!=="Engine.Texture")continue;
            const {f,mips,palette}=readTexture(pkg,water?waterPreview(pkg,e):e);
            const m=mips[0];
            if(f===10||!m||m.w*m.h>4096**2)continue;
            const pixels=rgba(m,f,palette);
            let ktx,thumbnail;
            textures.set(ref,{size:[m.w,m.h],get bytes(){return thumbnail??=png(m.w,m.h,pixels);},
              game:()=>ktx??=texture2D([{w:m.w,h:m.h,pixels}])});
          }catch(err){console.warn("BSP texture",ref,err.message);}
        }
      }catch(err){console.warn("BSP package",name,err.message);}
    }
  }
  return textures;
}

// The compiled model stores the final world-space base and two texture
// axes. Some vectors were shared during compilation, so prefer this frame
// whenever the pinned map has an exact brush/polygon/material match.
function compiledFrames(pkg,brushes){
  const {data,positions,vectors}=coordinateTables(pkg);
  const matches=(ref,face,id)=>brushes.get(ref)?.polygons[face]?.materialRef===id;
  const {surfaces}=readModelTables(data,positions,"Model400",matches);
  const frames=new Map();
  for(const {ref,face,base,vectors:[,u,v]} of surfaces){
    const key=ref+"/"+face;
    if(frames.has(key))throw Error("Неоднозначная поверхность "+key);
    frames.set(key,{origin:positions[base],axes:[vectors[u],vectors[v]]});
  }
  return frames;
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
  const compiled=compiledFrames(pkg,brushes);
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
    catalog[key]={material,name,flags,...frame};
    names.set(name.toLowerCase(),material);
  }
  const textures=diffuse(client,names);
  for(const f of Object.values(catalog))f.size=textures.get(f.material)?.size;
  return {catalog,textures};
}
