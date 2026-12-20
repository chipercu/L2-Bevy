// Keep procedural sources separate from raster images. No source data is
// consulted at runtime. Only package-local, hash-matched references qualify.
import fs from "node:fs";
import {clientFile} from "./client-sources.mjs";
import {scanPackage} from "../tools/l2-world-extractor/materials/package-tables.mjs";
import {cursor,readMaterialProperties} from "../tools/l2-world-extractor/materials/properties.mjs";

export function readRamp(data,names,object){
  if(object?.classPath!=="Engine.Palette")return;
  const {tagBytes}=readMaterialProperties(data,names,object);
  const c=cursor(data,object.offset+tagBytes,object.offset+object.size);
  if(c.compact()===256&&c.left()===1024)return c.take(1024).toString("hex");
}

export function proceduralAttributes(assets,client){
  const effects=assets.filter(a=>["Fire.FireTexture","Fire.WetTexture"].includes(a.classPath));
  const textures=new Map(assets.filter(a=>a.kind==="texture"&&a.surface?.digest).map(a=>[a.packageHash+":"+a.ref,a.id]));
  const result={};
  for(const [file,list] of Object.entries(Object.groupBy(effects,n=>n.file))){
    let raw;
    const pkg=scanPackage(fs.readFileSync(clientFile(file,client)),file.split("/").at(-1),
      {textureMetadata:false,onPackage:p=>raw=p});
    for(const a of list){
      if(pkg.sha256!==a.packageHash)throw Error("Изменился пакет "+file);
      const obj=raw.exports[a.ref-1];
      if(obj?.classPath!==a.classPath||obj.path!==a.path)continue;
      const {tags}=readMaterialProperties(raw.data,raw.names,obj);
      const field=name=>{
        const found=tags.filter(t=>t.name===name);
        if(found.length===1)return found[0].decoded;
      };
      if(a.classPath==="Fire.WetTexture"){
        const source=textures.get(a.packageHash+":"+field("SourceTexture")?.ref);
        if(source)result[a.id]={source};
      }else{
        const ramp=readRamp(raw.data,raw.names,raw.exports[field("Palette")?.ref-1]);
        if(!ramp)continue;
        const params={};
        for(const name of ["RenderHeat","FX_Heat","FX_Area","FX_Frequency","FX_Phase","SparkType"]){
          const v=field(name)?.value;
          if(Number.isInteger(v)&&v>=0&&v<=255)params[name]=v;
        }
        result[a.id]={ramp,params};
      }
    }
  }
  return result;
}
