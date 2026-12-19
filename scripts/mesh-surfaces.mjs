// One selected model. Rust validates the shader profile and decodes all authored mips.
import fs from "node:fs";
import path from "node:path";
import {createHash} from "node:crypto";
import {spawnSync} from "node:child_process";
import {clientFile} from "./client-sources.mjs";
import {scanPackage,packageName} from "../tools/l2-world-extractor/materials/package-tables.mjs";

function expect(ok,message){
  if(!ok)throw Error(message);
}

// Rust validates serialized settings. Check the full resolved input graph again
// when importing or rebuilding a saved descriptor.
export function shaderSurface(asset,record){
  const {type,textureRef,alphaRef,doubleSided,outputBlending,twoSided}=record;
  if(type==="finalBlend"){
    const [input]=asset.links;
    const {frame,mode}=record;
    expect(asset.classPath==="Engine.FinalBlend"&&asset.links.length===1&&input.property==="Material"&&
      input.targetId&&input.ref===textureRef&&asset.dependencies.length===1&&asset.dependencies[0]===input.targetId&&
      Number.isInteger(frame)&&({0:"opaque",2:"alpha",8:"add"})[frame]===mode&&typeof mode==="string"&&
      (twoSided===null||typeof twoSided==="boolean"),"Неподдерживаемый FinalBlend");
    return {type,texture:input.targetId,frame,mode,twoSided};
  }
  const texture=asset.links.find(l=>l.property==="Diffuse")?.targetId;
  const inputs={
    mask:"Diffuse,Opacity",
    diffusePreview:"Diffuse",
    opacityPreview:"Diffuse,Opacity",
    litDiffusePreview:"Diffuse,SelfIllumination,SelfIlluminationMask"
  };
  expect(asset.kind==="material"&&asset.classPath==="Engine.Shader"&&texture&&
    asset.dependencies.length===1&&asset.dependencies[0]===texture&&
    asset.links.map(l=>l.property).sort().join(",")===inputs[type]&&
    asset.links.every(l=>l.ref===textureRef&&l.targetId===texture),"Не совпадают входы "+asset.path);
  if(type==="mask"){
    expect(doubleSided===true&&Number.isInteger(alphaRef)&&alphaRef>=0&&alphaRef<=255);
    return {type,texture,alphaRef,doubleSided};
  }
  expect((outputBlending===null||outputBlending===1)&&(twoSided===null||typeof twoSided==="boolean"));
  return {type,texture,outputBlending,twoSided};
}

export function readSurfaces(root,client,byId,mesh,slots){
  const groups=new Map(),selected=new Set();
  function add(id){
    if(selected.has(id))return;
    const asset=byId.get(id);
    expect(asset&&["Engine.Texture","Engine.Shader","Engine.FinalBlend"].includes(asset.classPath),
      "Для этого слота пока нет поддерживаемого материала");
    expect(selected.size<128,"Слишком много входов модели");
    selected.add(id);
    if(!groups.has(asset.file))groups.set(asset.file,[]);
    groups.get(asset.file).push(asset);
    if(asset.kind==="material")for(const link of asset.links)add(link.targetId);
  }
  for(const slot of slots)add(mesh.links[slot]?.targetId);
  const surfaces=new Map();
  let budget=64*1024*1024;
  for(const [file,assets] of groups){
    const source=clientFile(file,client);
    const meta=source&&fs.lstatSync(source,{throwIfNoEntry:false});
    expect(meta?.isFile()&&meta.size<=256*1024*1024,"Проверьте исходный пакет "+file);
    const input=fs.readFileSync(source);
    const digest=createHash("sha256").update(input).digest("hex");
    expect(assets.every(a=>a.packageHash===digest),"Изменился пакет "+file+". Повторите экспорт GLB.");
    const exe=path.resolve(root,"data/editor-tools/asset-index.exe");
    const run=spawnSync(exe,["--surfaces",packageName(file),...assets.map(a=>String(a.ref))],{
      input:scanPackage(input,file,{tableReader:bytes=>bytes}),timeout:60000,windowsHide:true,maxBuffer:budget+1024*1024
    });
    if(run.error)throw run.error;
    expect(run.status===0,"Неподдерживаемый материал или текстура в "+file+" · "+run.stderr.toString().trim());
    let data=run.stdout;
    for(const asset of assets){
      const end=data.indexOf(10);
      expect(end>0,"Нет описания текстуры");
      const entry=JSON.parse(data.subarray(0,end));
      expect(entry.ref===asset.ref&&entry.path===asset.path,"Другая ревизия "+asset.path);
      data=data.subarray(end+1);
      if(entry.type==="texture"&&asset.kind==="texture"){
        expect(entry.bytes>0&&entry.bytes<=data.length&&entry.bytes<=budget,"Превышен бюджет текстур");
        const pixels=data.subarray(0,entry.bytes);
        data=data.subarray(entry.bytes);
        budget-=entry.bytes;
        const {format,width,height,levels}=entry;
        const record={type:"texture",format,width,height,levels,pixels};
        if(pixels.some((v,i)=>i%4===3&&v!==255))record.hasAlpha=true;
        surfaces.set(asset.id,record);
      }else{
        expect(entry.bytes===0);
        surfaces.set(asset.id,shaderSurface(asset,entry));
      }
    }
    expect(!data.length,"Лишние данные материалов");
  }
  for(const slot of slots){
    const surface=surfaces.get(mesh.links[slot].targetId);
    if(surface.type==="texture"){
      expect(!surface.hasAlpha||["blend","rgb"].includes(byId.get(mesh.links[slot].targetId).ir?.direct),"Текстура с альфа-каналом требует явного режима прозрачности");
    }else expect(surfaces.get(surface.texture)?.type==="texture","Нет текстуры материала");
  }
  return surfaces;
}
