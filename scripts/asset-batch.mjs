import {materialOp} from "./texture-levels.mjs";

import {createHash,randomUUID} from "node:crypto";

import {loadInventory} from "../tools/l2-world-extractor/static-mesh.mjs";
import {exportFile} from "./export-temp.mjs";
import {workingKtx,textureDir} from "./texture-levels.mjs";
import {placementFile,registry,history,meshFolder,publishCollection,libraryCatalog} from "./content-tree.mjs";

import {fileURLToPath,pathToFileURL} from "node:url";
import fs from "node:fs";
import path from "node:path";

const MiB=1024*1024;
const sha=b=>createHash("sha256").update(b).digest("hex");
function check(ok,message="Неверный ответ пакетного импортёра"){
  if(!ok)throw Error(message);
}

// Transfer only the reachable shader, combiner and leaf records.
// The native resolver selects typed edges and orders the worker requests.
function graphAssets(byId,ids,cache){
  const assets=Object.create(null),visited=new Map();
  function visit(id,depth){
    const a=byId.get(id);
    if(!a||visited.get(id)>=depth)return;
    visited.set(id,depth);
    if(!assets[id]){
      const {kind,file,classPath,path,packageHash,ref,ir,links}=a;
      assets[id]={id,dependencies:a.dependencies??[],kind,file,classPath,path,packageHash,ref,ir:{status:ir?.status,direct:ir?.direct,tags:ir?.tags},links,cached:cache?.get(id)??0};
    }
    if(depth&&a.kind==="material")for(const link of a.links??[])visit(link.targetId,depth-1);
  }
  for(const id of ids)visit(id,2);
  return assets;
}
export function shaderSurface(a,record,byId){
  const assets=record.type==="layerPreview"?graphAssets(byId,[a.id]):{};
  return materialOp("resolveSurface",a,assets,record);
}
// stdout may split a header or pixel array anywhere. Bound both independently.
export async function* batchFrames(stream){
  let line="",meta,pixels,offset=0;
  for await(let chunk of stream){
    while(chunk.length){
      if(!meta){
        const end=chunk.indexOf(10);
        line+=chunk.subarray(0,end<0?chunk.length:end).toString("latin1");
        check(line.length<=65536);
        if(end<0)break;
        meta=JSON.parse(Buffer.from(line,"latin1").toString("utf8"));
        line="";
        chunk=chunk.subarray(end+1);
        const size=meta.record?.bytes??0;
        check(Number.isSafeInteger(size)&&size>=0&&size<=24*MiB);
        pixels=Buffer.alloc(size);
        offset=0;
      }
      const n=chunk.copy(pixels,offset);
      offset+=n;
      chunk=chunk.subarray(n);
      if(offset===pixels.length){
        yield {meta,pixels};
        meta=pixels=null;
      }
    }
  }
  check(!line&&!meta,"Неполный ответ пакетного импортёра");
}

const hash=sha;
const digest=/^[a-f0-9]{64}$/;
const json=value=>Buffer.from(JSON.stringify(value));
const indexAssets=assets=>new Map(assets.map(a=>[a.id,a]));
const legacy=root=>path.join(root,"data/static-mesh");
function atomic(file,bytes){
  fs.mkdirSync(path.dirname(file),{recursive:true});
  const temp=file+"."+randomUUID()+".tmp";
  fs.writeFileSync(temp,bytes,{flag:"wx"});
  fs.renameSync(temp,file);
}

function verified(file,id){
  check(digest.test(id)&&fs.lstatSync(file).isFile());
  const bytes=fs.readFileSync(file);
  check(hash(bytes)===id,"Не совпадает SHA-256 "+path.basename(file));
  return bytes;
}

function store(file,bytes,id){
  if(!fs.existsSync(file))atomic(file,bytes);
  verified(file,id);
}

function rebuildFiles(root,rows){
  if(!rows.length)return new Map();
  const input=rows.map(row=>JSON.stringify(row)+"\n").join("");
  const files=new Map(JSON.parse(registry(root,["--rebuild-assets"],input)));
  check(files.size===rows.length&&rows.every(row=>files.has(row.id)));
  return files;
}

function compile(workspace,models,byId){
  const rows=models.map(model=>{
    const asset=byId.get(model.assetId);
    check(asset?.kind==="mesh"&&!asset.working,"Неверная привязка GLB");
    const {id,kind,path,packageHash,ref,qualified,links}=asset;
    const {game,...working}=model;
    asset.working=working;
    return {id,kind,path,packageHash,ref,qualified,links,model:working};
  });
  return rebuildFiles(workspace,rows);
}

function writeSurfaces(root,assets,outputs,byId=new Map(assets.map(a=>[a.id,a])),checkDisk){
  const materials=[];
  for(const a of assets){
    const s=a.surface;
    if(!s||a.kind==="mesh")continue;
    checkDisk?.();

    if(s.type==="texture"){
      check(digest.test(s.digest));
      const bytes=workingKtx(textureDir(root),s),sha256=hash(bytes);
      outputs.set(a.id,{file:"textures/"+sha256+".ktx2",sha256,bytes:bytes.length});
    }else{
      const textureRef=a.links.find(l=>l.property===(s.type==="finalBlend"?"Material":"Diffuse"))?.ref;
      const normalized=shaderSurface(a,{...s,textureRef},byId);
      check(JSON.stringify(normalized)===JSON.stringify(s),"Неверное описание материала");
      materials.push({id:a.id,kind:"material",descriptor:JSON.stringify({schema:1,...s})});
    }
  }
  for(const [id,file] of rebuildFiles(root,materials))outputs.set(id,file);
}

// Keep imported surfaces only while the complete linked source revision matches.
function carrySurfaces(root,assets){
  const index=history(root);
  if(!index)return;
  const rows=assets.map(({id,kind,packageHash,ref,links,surface,ir})=>
    ({id,kind,packageHash,ref,links,checkAlpha:!surface&&!!ir}));
  const keep=JSON.parse(registry(root,["--read-assets","carry",index.current],json(rows)));
  for(const a of assets)if(keep[a.id])a.surface=keep[a.id];
}

export function publishMeshes(root,workspace,catalog){
  const {schema,models,registry,errors,warnings,unlinked}=catalog;
  const report={errors,warnings,unlinked};
  check(schema===1&&registry?.schema===1&&models.length>0);
  const assets=registry.assets.map(a=>({...a}));
  const byId=indexAssets(assets);
  check(byId.size===assets.length,"Повтор AssetId");
  check(assets.filter(a=>a.kind==="mesh").length===models.length,"Неполный список моделей");
  carrySurfaces(workspace,assets);
  const outputs=compile(workspace,models,byId);
  writeSurfaces(workspace,assets,outputs);
  return publishCollection(workspace,"staticMesh",assets,
    {...report,issues:registry.issues,models:models.map(m=>m.assetId)},outputs);
}

// Rebuild from working files alone, even if the generated index was removed.
export function rebuildLibrary(root,workspace=root){
  const {current}=history(workspace);
  buildLibrary(workspace);
  check(history(workspace).current===current,"Версия изменилась. Обновите библиотеку.");
  return current;
}

// Restore the active build without publishing a new revision or modifying edits.
export function buildLibrary(root){
  return registry(root,["--restore-library"]);
}

export function migrateLibrary(root,workspace=root){
  if(history(workspace))return false;
  const file=path.join(legacy(workspace),"catalog.json");
  if(!fs.existsSync(file))return false;
  const catalog=JSON.parse(fs.readFileSync(file));
  if(!catalog.registry)return false;
  for(const m of catalog.models){
    check(digest.test(m.digest));
    const name=m.digest+".glb";
    const bytes=verified(path.join(legacy(workspace),name),m.digest);
    store(path.join(meshFolder(workspace),name),bytes,m.digest);
  }
  return publishMeshes(root,workspace,catalog);
}

export function compilePlacements(root,workspace,client,revision){
  const catalog=libraryCatalog(workspace);
  check(revision&&catalog.current===revision,"Версия изменилась. Обновите библиотеку.");
  const {regions,packages,warnings}=loadInventory(root,null,client);
  const input={revision,warnings,packages:packages.map(({file,sha256,version,license})=>({file,sha256,version,license})),
    models:catalog.models.map(({assetId,ref,file,path,packageHash,game})=>({assetId,ref,file,path,packageHash,game})),
    regions:regions.map(({map,issues,models,actors})=>({map,issues,models:models.map(({ref,target})=>({ref,target})),
      actors:actors.map(({ref,levelIndex,location,rotation,drawScale,drawScale3D,prePivot,meshRef,error,tags})=>
        ({ref,levelIndex,location,rotation,drawScale,drawScale3D,prePivot,meshRef,invalid:!!error,
          rotationRate:tags?.some(t=>t.name==="RotationRate")}))}))};
  return JSON.parse(registry(workspace,["--world-report"],Buffer.from(JSON.stringify(input))));
}

export function buildPlacements(root,workspace,client,revision){
  const report=compilePlacements(root,workspace,client,revision);
  const bytes=Buffer.from(JSON.stringify(report)+"\n");
  const folder=path.join(workspace,"content/Maps");
  const file=placementFile(workspace);
  fs.mkdirSync(folder,{recursive:true});
  check(libraryCatalog(workspace).current===revision,"Версия изменилась. Обновите библиотеку.");
  const changed=!fs.existsSync(file)||!fs.readFileSync(file).equals(bytes);
  if(changed)exportFile(workspace,file,bytes);
  return {report,changed,digest:hash(bytes)};
}

if(process.argv[1]&&pathToFileURL(process.argv[1]).href===import.meta.url){
  const root=fileURLToPath(new URL("../",import.meta.url));
  if(process.argv[2]==="--placements"){
    try{
      const {report,changed,digest}=buildPlacements(root,root,process.env.L2_EDITOR_IMPORT_ROOT,process.argv[3]);
      console.log("Размещения · локальная проверка · "+(changed?"отчёт обновлён":"без изменений")+" · "+digest.slice(0,12));
      for(const region of report.regions){
        const {total,assigned,review,missingBuild=0,outside=0,scale=0,pivot=0}=region.counts;
        const other=total-assigned-missingBuild-outside-scale-pivot;
        console.log(region.id+" · в чанках "+assigned+" из "+total+" · чанков "+region.chunks.length+
          " · из размещённых требуют сверки "+review);
        console.log("Без сборки "+missingBuild+" · вне сетки "+outside+" · масштаб "+scale+
          " · PrePivot "+pivot+" · прочие пропуски "+other);
      }
      for(const {file,version,license,count} of report.missingByPackage.slice(0,5)){
        console.log(file+" ("+version+"/"+license+") · без сборки "+count);
      }
      console.log("Черновик · content/Maps/placements.json");
    }catch(error){console.error("Проверка размещений прервана · "+error.message);process.exitCode=1;}
  }else{
    throw Error("Неизвестная операция библиотеки");
  }
}
