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

const edge=(a,name)=>a?.links?.find(l=>l.property===name);
import {materialOp} from "./texture-levels.mjs";

function inputs(asset,byId){
  const link=edge(asset,asset.classPath==="Engine.FinalBlend"?"Material":"Diffuse");
  const target=byId.get(link?.targetId);
  return {target,base:byId.get(edge(target,"Material1")?.targetId),
    fade:byId.get(edge(target,"Material2")?.targetId)};
}
export function surfaceInput(asset,byId){
  return materialOp("input",asset,inputs(asset,byId))??undefined;
}
export function shaderSurface(asset,record,byId){
  return materialOp("surface",asset,record,record.type==="layerPreview"?inputs(asset,byId):null);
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
