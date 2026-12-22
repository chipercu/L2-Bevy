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

// A null reference is distinct from an unresolved nonzero import.
export const unassigned=link=>link?.status==="null"&&link.ref===0&&link.targetId==null;
function field(a,name){
  const tags=a?.ir?.tags?.filter(t=>t.name===name)??[];
  expect(tags.length<=1,"Повтор свойства "+name);
  return tags[0]?.value;
}
export function directMode(asset){
  if(field(asset,"bMasked")===true&&field(asset,"bAlphaTexture")!==true)return "cutout";
  return asset.ir?.direct??"unresolved";
}
export function maskThreshold(asset){
  const ref=field(asset,"AlphaRef");
  if(ref===undefined)return null;
  expect(Number.isInteger(ref)&&ref>=0&&ref<=255,"Недопустимый AlphaRef");
  return ref;
}

const edge=(a,name)=>a?.links.find(l=>l.property===name);
// Resolve a single supported layer. Unused links remain in the source graph.
export function surfaceInput(asset,byId){
  const source=edge(asset,asset.classPath==="Engine.FinalBlend"?"Material":"Diffuse");
  const target=byId.get(source?.targetId);
  if(target?.classPath==="Engine.Texture")return {ref:source.ref,texture:target.id};
  if(asset.classPath!=="Engine.Shader"||field(asset,"OutputBlending")!==3||
      target?.classPath!=="Engine.Combiner"||target.ir.status!=="linked"||
      field(target,"CombineOperation")!==2||field(target,"Modulate2X")!==true||
      target.links.length!==2||target.packageHash!==asset.packageHash)return;
  const base=byId.get(edge(target,"Material1")?.targetId);
  const fade=byId.get(edge(target,"Material2")?.targetId);
  if(base?.classPath!=="Engine.Texture"||fade?.classPath!=="Engine.FadeColor"||
      fade.packageHash!==asset.packageHash||fade.ir.status!=="linked"||field(fade,"ColorFadeType")!==1)return;
  const period=field(fade,"FadePeriod"),phase=field(fade,"FadePhase");
  if(!Number.isFinite(period)||period<0.02||period>360||!Number.isFinite(phase)||Math.abs(phase)>64)return;
  function tint(name){
    const v=field(fade,name);
    expect(v?.length===4&&v.every(x=>Number.isInteger(x)&&x>=0&&x<256),"Цвет FadeColor");
    return [v[2]/255,v[1]/255,v[0]/255];
  }
  return {ref:source.ref,texture:base.id,fade:[...tint("Color1"),1/period,...tint("Color2"),phase]};
}

// Rust validates serialized settings. Check the full resolved input graph again
// when importing or rebuilding a saved descriptor.
export function shaderSurface(asset,record,byId){
  const {type,textureRef,alphaRef,doubleSided,outputBlending,twoSided}=record;
  if(type==="layerPreview"){
    const input=surfaceInput(asset,byId);
    const blend=field(asset,"OutputBlending"),opacity=edge(asset,"Opacity");
    const mode=blend===1||field(asset,"AlphaTest")===true?"cutout":
      [3,5].includes(blend)?"glow":opacity?"blend":"opaque";
    expect(asset.classPath==="Engine.Shader"&&input&&input.ref===textureRef&&mode===record.mode&&
      (!opacity||opacity.targetId===edge(asset,"Diffuse")?.targetId)&&
      (!input.fade||mode==="glow"),"Изменились входы слоя "+asset.path);
    return {type,texture:input.texture,mode,...(input.fade?{fade:input.fade}:{})};
  }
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
    if(asset.kind==="material")add(surfaceInput(asset,byId)?.texture);
  }
  for(const slot of slots)if(!unassigned(mesh.links[slot]))add(mesh.links[slot]?.targetId);
  expect(selected.size,"Нет назначенных материалов");
  const surfaces=new Map();
  let budget=64*1024*1024;
  for(const [file,assets] of groups){
    const source=clientFile(file,client);
    const meta=source&&fs.lstatSync(source,{throwIfNoEntry:false});
    expect(meta?.isFile()&&meta.size<=256*1024*1024,"Проверьте исходный пакет "+file);
    const input=fs.readFileSync(source);
    const digest=createHash("sha256").update(input).digest("hex");
    expect(assets.every(a=>a.packageHash===digest),"Изменился пакет "+file+". Повторите экспорт GLB.");
    const exe=path.resolve(root,".local/editor-tools/asset-index.exe");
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
        expect(format!=="G16","Карта данных G16 не подходит для цветового входа");
        const record={type:"texture",format,width,height,levels,pixels};
        if(pixels.some((v,i)=>i%4===3&&v!==255))record.hasAlpha=true;
        surfaces.set(asset.id,record);
      }else{
        expect(entry.bytes===0);
        surfaces.set(asset.id,shaderSurface(asset,entry,byId));
      }
    }
    expect(!data.length,"Лишние данные материалов");
  }
  for(const slot of slots){
    if(unassigned(mesh.links[slot]))continue;
    const surface=surfaces.get(mesh.links[slot].targetId);
    if(surface.type==="texture"){
      expect(!surface.hasAlpha||["blend","rgb","cutout"].includes(directMode(byId.get(mesh.links[slot].targetId))),"Текстура с альфа-каналом требует явного режима прозрачности");
    }else expect(surfaces.get(surface.texture)?.type==="texture","Нет текстуры материала");
  }
  return surfaces;
}

export function bindings(mesh,byId,files){
  return mesh.surface?.slots.map(slot=>slotSurface(mesh,slot,byId,files));
}

export function slotSurface(mesh,slot,byId,files){
  if(unassigned(mesh.links[slot]))return {slot,empty:true,preview:"unassigned"};
  const id=mesh.links[slot].targetId;
  const resource=byId.get(id);
  const shader=resource.kind==="material";
  const texture=shader?resource.surface.texture:id;
  const file=files.get(texture);
  expect(file?.kind==="texture"&&/^[a-f0-9]{64}$/.test(file.sha256),"Нет сборки текстуры");
  const entry={slot,id,texture,digest:file.sha256};
  if(!shader&&resource.surface.hasAlpha){
    const mode=directMode(resource);
    expect(["blend","rgb","cutout"].includes(mode),"Нет режима прямой текстуры");
    if(mode==="cutout")entry.alphaRef=maskThreshold(resource);
    entry.preview={blend:"textureAlpha",rgb:"textureRgb",cutout:"textureCutout"}[mode];
  }
  if(shader){
    if(resource.surface.type!=="mask")entry.preview=resource.surface.type;
    if(entry.preview==="layerPreview")entry.mode=resource.surface.mode;
    else if(resource.surface.outputBlending===1)entry.mode="cutout";
    const material=files.get(id);
    expect(/^[a-f0-9]{64}$/.test(material?.sha256));
    entry.material=material.sha256;
  }
  return entry;
}
