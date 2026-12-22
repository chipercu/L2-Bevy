import {createInterface} from "node:readline";
import {unassigned} from "./content-tree.mjs";
import {materialOp} from "./texture-levels.mjs";
import {scanPackage,packageName} from "../tools/l2-world-extractor/materials/package-tables.mjs";
import {spawn,spawnSync} from "node:child_process";
import {createHash,randomUUID} from "node:crypto";
import {clientFile,clientRoot} from "./client-sources.mjs";
import {openRanges,supply} from "./package-ranges.mjs";
import {loadInventory} from "../tools/l2-world-extractor/static-mesh.mjs";
import {exportFile,exportTemp} from "./export-temp.mjs";
import {workingKtx,levelFile,storeLevels,promoteLevels,textureDir} from "./texture-levels.mjs";
import {placementFile,syncTree,registry,history,snapshot,meshFolder,publish,publishCollection,libraryCatalog,contentView} from "./content-tree.mjs";
import {glbProfile} from "../web/static-glb.mjs";
import {fileURLToPath,pathToFileURL} from "node:url";
// Local bridge to the Rust batch worker. It requests one verified source at a
// time and sends one surface at a time. No package or pixel list is accumulated.
import fs from "node:fs";
import path from "node:path";

const MiB=1024*1024;
const sha=b=>createHash("sha256").update(b).digest("hex");
function check(ok,message="Неверный ответ пакетного импортёра"){
  if(!ok)throw Error(message);
}

function openSource(client,asset){
  const file=clientFile(asset.file,client);
  const stat=file&&fs.lstatSync(file,{throwIfNoEntry:false});
  check(stat?.isFile(),"Проверьте исходный пакет "+asset.file);
  const source=openRanges(file,asset.file,stat.size);
  if(source.hash!==asset.packageHash){
    source.close();
    throw Error("Изменился пакет "+asset.file+". Повторите экспорт GLB.");
  }
  return source;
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

async function send(stream,data){
  const word=Buffer.alloc(4);
  word.writeUInt32LE(data.length);
  stream.write(word);
  await new Promise((resolve,reject)=>stream.write(data,e=>e?reject(e):resolve()));
}

// Use a single native scanner for the revision. Only provide checked byte ranges
// and the same ICU ordering used by the editor for cyclic clips.
export async function scanAnimations(root,revision,client,previous,progress=()=>{}){
  const exe=path.resolve(root,".local/editor-tools/asset-index.exe");
  const child=spawn(exe,["--scan-animations",revision],{cwd:root,windowsHide:true});
  let failure="",source,report,sorted=false;
  const keys=[],animations=[];
  child.stderr.setEncoding("utf8").on("data",s=>failure=(failure+s).slice(-1024));
  child.stdin.on("error",()=>{});
  const done=new Promise(resolve=>{
    child.once("error",e=>{failure=e.message;resolve(-1)});
    child.once("close",resolve);
  });
  try{
    for await(const line of createInterface({input:child.stdout,crlfDelay:Infinity})){
      const msg=JSON.parse(line);
      if(msg.file){
        source?.close();source=null;
        source=openSource(client,msg);
        const size=Buffer.alloc(4);
        size.writeUInt32LE(source.size);
        child.stdin.write(size);
        if(msg.index%25===0||msg.index===msg.total)progress("AnimNext · "+msg.index+" / "+msg.total);
      }else if(msg.range)await supply(child.stdin,source,msg.range);
      else if(msg.key)keys.push(msg.key);
      else if(!sorted&&msg.sort===keys.length){
        source?.close();source=null;
        sorted=true;
        const order=keys.map((_,i)=>i).sort((i,j)=>{
          const a=keys[i],b=keys[j];
          return Number(b[0])-Number(a[0])||a[1].localeCompare(b[1],"en",{numeric:true})||a[2].localeCompare(b[2]);
        });
        await send(child.stdin,json([order,previous]));
      }else if(sorted&&msg.clip)animations.push(msg.clip);
      else if(sorted&&msg.report&&!report)report=msg.report;
      else throw Error("Неверная запись анимации");
    }
    check(await done===0&&report?.revision===revision,"Ошибка AnimNext · "+failure.trim());
    return {animations,report};
  }finally{
    source?.close();
    child.stdin.end();
    if(child.exitCode===null)child.kill();
    await done;
  }
}

export async function importAnimations(root,revision,client,progress=()=>{}){
  const {library}=await import("./material-store.mjs");
  const valid=()=>client&&client===clientRoot(root)&&history(root)?.current===revision;
  check(valid()&&digest.test(revision),"Проверьте источник и каталог");
  const old=library(root);
  const {animations,report}=await scanAnimations(root,revision,client,old.animations??[],progress);
  check(valid()&&library(root).revision===old.revision,"Источник или библиотека изменились за время импорта");
  if(JSON.stringify(old.animations??[])!==JSON.stringify(animations))
    syncTree(root,null,{...old,animations,revision:old.revision+1},true);
  progress("Анимации · "+report.clips+" · циклов "+report.loops+" · проблем "+report.issues.length);
  return report;
}

export async function runBatch(root,client,byId,models,cache,stage,progress,images=[]){
  const packages=new Map(),results=new Map(),rejected=[],accepted=[];
  const pending=new Set(models.keys());
  check(!images.length||models.size===0);
  const sources=new Map();
  if(images.length)for(const a of byId.values()){
    if(!a.file?.toLowerCase().endsWith(".utx"))continue;
    const stem=path.posix.basename(a.file).slice(0,-4).toLowerCase();
    if(!sources.has(stem))sources.set(stem,a);
    else if(sources.get(stem)?.file!==a.file)sources.set(stem,null);
  }
  const links=Array.from(models,([id,slots])=>[id,slots.map(i=>byId.get(id).links[i])]);
  const ids=images.length?images:links.flatMap(([,group])=>group.map(l=>l?.targetId));
  const graph=materialOp("batchGraph",graphAssets(byId,ids,cache),links,images);
  const entries=new Set(graph.entries);
  for(const [hash,id] of Object.entries(graph.packages))packages.set(hash,byId.get(id));
  const plan=Buffer.from(graph.plan);
  const child=spawn(path.resolve(root,".local/editor-tools/asset-index.exe"),["--batch-materials"],
    {windowsHide:true,timeout:images.length?Math.max(300000,images.length*1000):300000});
  let failure="",active,source,external,dependency;
  child.stderr.on("data",b=>failure=(failure+b).slice(-1000));
  child.stdin.on("error",()=>{}); // The worker reports frame errors on stderr.
  const done=new Promise(resolve=>{
    child.once("error",e=>{failure=e.message;resolve(-1);});
    child.once("close",resolve);
  });
  const requested=new Set();
  try{
    await send(child.stdin,plan);
    for await(const {meta,pixels} of batchFrames(child.stdout)){
      if(meta.package){
        check(!external&&!dependency);
        active=packages.get(meta.package);
        check(active&&!requested.has(meta.package));
        requested.add(meta.package);
        progress("Пакет "+requested.size+" из "+meta.total+" · "+active.file);
        source?.close();
        source=null;
        source=openSource(client,active);
        const word=Buffer.alloc(4);
        word.writeUInt32LE(source.size);
        child.stdin.write(word);
      }else if(meta.palette){
        check(images.length&&source&&!external&&!dependency);
        const a=sources.get(meta.palette.split(".")[0].toLowerCase());
        check(a,"Не найден однозначный пакет палитры "+meta.palette);
        external=openSource(client,a);
        dependency={file:a.file,packageHash:a.packageHash,path:meta.palette};
        const word=Buffer.alloc(4);
        word.writeUInt32LE(external.size);
        child.stdin.write(word);
      }else if(meta.resume){
        check(external&&dependency);
        external.close();external=null;
      }else if(meta.range){
        await supply(child.stdin,external??source,meta.range);
      }else if(meta.model){
        check(pending.delete(meta.model));
        if(meta.error)rejected.push({id:meta.model,asset:meta.asset,reason:meta.error});
        else accepted.push(meta.model);
      }else{
        const a=byId.get(meta.asset),r=meta.record;
        check(active&&a&&entries.has(a.id)&&!cache.has(a.id)&&!results.has(a.id)&&
          a.packageHash===active.packageHash&&a.ref===r.ref&&a.path===r.path);
        if(r.type==="texture"){
          check(a.kind==="texture"&&pixels.length>0);
          const {type,format,width,height,levels}=r,digest=sha(pixels);
          const record={type,format,width,height,levels,digest};
          stage(digest,pixels,record);
          if(dependency){
            check(!external&&format==="P8");
            record.palette=dependency;
            dependency=null;
          }
          if(format!=="G16"&&pixels.some((v,i)=>i%4===3&&v!==255))record.hasAlpha=true;
          results.set(a.id,record);
        }else{
          check(r.bytes===0);
          results.set(a.id,shaderSurface(a,r,byId));
        }
      }
    }
    check(await done===0,"Импорт прерван · "+failure.trim());
    check(!pending.size&&!external&&!dependency&&(!images.length||results.size===images.length));
    return {accepted,rejected,results,packages:requested.size,requested};
  }finally{
    external?.close();
    source?.close();
    child.stdin.end();
    if(child.exitCode===null)child.kill();
    await done;
  }
}

export function verifySources(client,byId,models,requested){
  const ids=new Set();
  for(const id of models)for(const link of byId.get(id).links)if(link.targetId)ids.add(link.targetId);
  const graph=graphAssets(byId,ids);
  for(const id of ids)for(const key of byId.get(id)?.dependencies??[]){
    const a=byId.get(key);
    if(a&&!graph[key])graph[key]={id:key,kind:a.kind,file:a.file,packageHash:a.packageHash};
  }
  const remaining=materialOp("batchSources",graph,[...ids],[...requested]);
  for(const id of remaining)openSource(client,byId.get(id)).close();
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

// Fill only catalogued images without a payload. Decode and validate the whole
// set before publishing. Existing models, edits and runtime outputs are reused.
export async function fillTextures(root,client,revision,progress=()=>{},verify=()=>{}){
  const index=history(root);
  check(revision&&revision===index?.current,"Изменилась версия библиотеки");
  const [state,generated]=contentView(root,revision,"inputs"),byId=new Map(state.assets.map(a=>[a.id,a]));
  const missing=state.assets.filter(a=>a.kind==="texture"&&
    (!a.surface||!fs.existsSync(levelFile(textureDir(root),a.surface))));
  if(!missing.length)return {current:revision,added:0};
  const outputs=new Map(generated.filter(a=>a.file).map(a=>[a.id,a]));
  check(missing.every(a=>a.surface||!outputs.has(a.id)));
  const job=exportTemp(root,"textures");
  let packages;
  try{
    const dir=job.dir;
    const batch=await runBatch(root,client,byId,new Map(),new Map(),
      (_,pixels,s)=>storeLevels(dir,s,pixels),progress,missing.map(a=>a.id));
    packages=batch.packages;
    for(const a of missing){
      const original=batch.results.get(a.id);
      check(original?.type==="texture");
      if(a.surface)check(original.digest===a.surface.digest,"Данные оригинального клиента изменились");
      a.surface=original;
      verify(a,workingKtx(dir,a.surface));
    }
    check(history(root).current===revision,"Изменилась версия библиотеки");
    for(const a of missing)promoteLevels(dir,textureDir(root),a.surface);
  }finally{job.close();}
  writeSurfaces(root,missing,outputs,byId);
  const report=placementFile(root);
  const saved=fs.existsSync(report)?fs.readFileSync(report):null;
  const placements=saved&&JSON.parse(saved);
  check(history(root).current===revision,"Изменилась версия библиотеки");
  const current=publish(root,state.assets,state.imports,outputs,revision);
  let updated=false;
  try{
    if(placements?.revision===revision){
      atomic(report,json({...placements,revision:current}));
      updated=true;
    }
    syncTree(root);
  }catch(error){
    if(history(root).current===current){
      registry(root,["--rollback-assets",current],json(index));
      if(updated)atomic(report,saved);
    }
    throw error;
  }
  return {current,added:missing.length,packages};
}

function readSurfaces(root,client,byId,mesh,slots){
  const links=slots.map(i=>mesh.links[i]);
  const assetsById=graphAssets(byId,links.map(l=>l?.targetId));
  const {groups,modes}=materialOp("selectedGraph",assetsById,links);
  const surfaces=new Map();
  let budget=64*1024*1024;
  for(const [file,ids] of Object.entries(groups)){
    const assets=ids.map(id=>byId.get(id));
    const source=clientFile(file,client);
    const meta=source&&fs.lstatSync(source,{throwIfNoEntry:false});
    check(meta?.isFile()&&meta.size<=256*1024*1024,"Проверьте исходный пакет "+file);
    const input=fs.readFileSync(source);
    const digest=createHash("sha256").update(input).digest("hex");
    check(assets.every(a=>a.packageHash===digest),"Изменился пакет "+file+". Повторите экспорт GLB.");
    const exe=path.resolve(root,".local/editor-tools/asset-index.exe");
    const run=spawnSync(exe,["--surfaces",packageName(file),...assets.map(a=>String(a.ref))],{
      input:scanPackage(input,file,{tableReader:bytes=>bytes}),timeout:60000,windowsHide:true,maxBuffer:budget+1024*1024
    });
    if(run.error)throw run.error;
    check(run.status===0,"Неподдерживаемый материал или текстура в "+file+" · "+run.stderr.toString().trim());
    let data=run.stdout;
    for(const asset of assets){
      const end=data.indexOf(10);
      check(end>0,"Нет описания текстуры");
      const entry=JSON.parse(data.subarray(0,end));
      check(entry.ref===asset.ref&&entry.path===asset.path,"Другая ревизия "+asset.path);
      data=data.subarray(end+1);
      if(entry.type==="texture"&&asset.kind==="texture"){
        check(entry.bytes>0&&entry.bytes<=data.length&&entry.bytes<=budget,"Превышен бюджет текстур");
        const pixels=data.subarray(0,entry.bytes);
        data=data.subarray(entry.bytes);
        budget-=entry.bytes;
        const {format,width,height,levels}=entry;
        check(format!=="G16","Карта данных G16 не подходит для цветового входа");
        const record={type:"texture",format,width,height,levels,pixels};
        if(pixels.some((v,i)=>i%4===3&&v!==255))record.hasAlpha=true;
        surfaces.set(asset.id,record);
      }else{
        check(entry.bytes===0);
        surfaces.set(asset.id,shaderSurface(asset,entry,byId));
      }
    }
    check(!data.length,"Лишние данные материалов");
  }
  for(const slot of slots){
    if(unassigned(mesh.links[slot]))continue;
    const surface=surfaces.get(mesh.links[slot].targetId);
    if(surface.type==="texture"){
      check(!surface.hasAlpha||["blend","rgb","cutout"].includes(modes[mesh.links[slot].targetId]),"Текстура с альфа-каналом требует явного режима прозрачности");
    }else check(surfaces.get(surface.texture)?.type==="texture","Нет текстуры материала");
  }
  return surfaces;
}

export function importSurfaces(root,workspace,client,revision,id){
  const index=history(workspace);
  check(index&&index.current===revision,"Версия изменилась. Обновите библиотеку.");
  const state=snapshot(workspace,revision);
  const byId=indexAssets(state.assets),mesh=byId.get(id);
  check(mesh?.kind==="mesh"&&mesh.working&&digest.test(mesh.working.digest),"Выберите модель текущей версии");
  const m=mesh.working;
  const bytes=verified(path.join(meshFolder(workspace),m.digest+".glb"),m.digest);
  const {mesh:geometry}=glbProfile(Uint8Array.from(bytes).buffer,m);
  const slots=geometry.primitives.map(p=>p.extras.sourceSlot);
  const result=readSurfaces(root,client,byId,mesh,slots);
  const job=exportTemp(workspace,"surfaces");
  try{
    const textures=[];
    for(const [key,{pixels,...surface}] of result){
      if(pixels){
        const alpha=surface.hasAlpha;
        delete surface.hasAlpha;
        surface.digest=hash(pixels);
        if(alpha)surface.hasAlpha=true;
        storeLevels(job.dir,surface,pixels);
        textures.push(surface);
      }
      byId.get(key).surface=surface;
    }
    check(history(workspace).current===revision,"Версия изменилась. Обновите библиотеку.");
    for(const texture of textures)promoteLevels(job.dir,textureDir(workspace),texture);
  }finally{job.close();}
  mesh.surface={slots};
  check(history(workspace).current===revision,"Версия изменилась. Обновите библиотеку.");
  return rebuildSnapshot(root,workspace,state);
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

function rebuildSnapshot(root,workspace,{assets,imports}){
  const records=new Map(assets.map(a=>[a.id,a]));
  check(imports.staticMesh,"Сначала экспортируйте модели");
  const {models:order,ids,...report}=imports.staticMesh;
  const models=order.map(id=>records.get(id).working);
  const owned=ids?ids.map(id=>records.get(id)):assets;
  for(const a of owned)delete a.working;
  const outputs=compile(workspace,models,indexAssets(assets));
  writeSurfaces(workspace,owned,outputs);
  return publishCollection(workspace,"staticMesh",owned,{...report,models:order},outputs);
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

export async function importBatch(root,workspace,client,revision,progress=()=>{},observe){
  const [state,files,cache,ids]=contentView(workspace,revision,"batch");
  const byId=indexAssets(state.assets),models=state.imports.staticMesh.models;
  const outputs=new Map(Object.entries(files)),cached=new Map(Object.entries(cache));
  for(const [id,mode] of cached)if(mode===2)byId.get(id).surface.hasAlpha=true;
  const pending=new Map(ids.map(id=>[id,null])),ready=models.length-ids.length;
  const job=exportTemp(workspace,"stage"),stage=job.dir;
  try{
    let result={accepted:[],rejected:[],results:new Map(),packages:0,requested:new Set()};
    if(pending.size){
      for(const id of pending.keys()){
        const model=byId.get(id).working;
        const bytes=verified(path.join(meshFolder(workspace),model.digest+".glb"),model.digest);
        const {mesh}=glbProfile(Uint8Array.from(bytes).buffer,model);
        pending.set(id,mesh.primitives.map(p=>p.extras.sourceSlot));
      }
      result=await runBatch(root,client,byId,pending,cached,(digest,pixels,record)=>{
        observe?.checkDisk?.();
        storeLevels(stage,record,pixels);
      },progress);
    }
    observe?.checkpoint?.();
    verifySources(client,byId,models,result.requested);
    const accepted=result.accepted.map(id=>[id,pending.get(id).map(i=>byId.get(id).links[i])]);
    const resources=Object.create(null);
    for(const id of new Set([...cached.keys(),...result.results.keys()])){
      const a=byId.get(id);
      resources[id]={kind:a.kind,cached:cached.has(id),staged:result.results.has(id),
        surface:result.results.get(id)??a.surface};
    }
    const used=materialOp("finishBatch",accepted,resources);
    for(const id of result.accepted){
      const mesh=byId.get(id),slots=pending.get(id);
      // Keep the same field order as rebuildSnapshot for stable revision hashes.
      const {working}=mesh;
      delete mesh.working;
      mesh.surface={slots};
      mesh.working=working;
    }
    for(const key of used){
      const a=byId.get(key);
      const s=result.results.get(key);
      check(s,"Неполный набор материалов");
      if(s.type==="texture"){
        promoteLevels(stage,textureDir(workspace),s);
      }
      a.surface=s;
    }
    const missing=state.assets.filter(a=>a.surface&&a.kind!=="mesh"&&!outputs.has(a.id));
    if(missing.length)progress("Подготовка игровых файлов · "+missing.length);
    writeSurfaces(workspace,missing,outputs,byId,observe?.checkDisk);
    check(history(workspace).current===revision,"Версия изменилась. Обновите библиотеку.");
    const current=result.accepted.length?publish(workspace,state.assets,state.imports,outputs,revision):revision;
    const report={revision:current,total:models.length,ready,added:result.accepted.length,
      packages:result.packages,decoded:result.results.size,built:missing.length,
      rejected:result.rejected.map(r=>({...r,
        path:byId.get(r.id).path,input:byId.get(r.asset)?.path}))};
    observe?.checkpoint?.();
    return report;
  }finally{
    job.close();
  }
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
  }else if(process.argv[2]==="--animations"){
    try{
      const report=await importAnimations(root,process.argv[3],process.env.L2_EDITOR_IMPORT_ROOT,console.log);
      if(report.issues.length)process.exitCode=2;
    }catch(error){console.error(error.message);process.exitCode=1;}
  }else if(process.argv[2]==="--textures"){
    try{
      const client=clientRoot(root);
      if(!client||client!==process.env.L2_EDITOR_IMPORT_ROOT)throw Error("Проверьте активный источник");
      const result=await fillTextures(root,client,process.argv[3],console.log);
      console.log("Добавлено текстур · "+result.added+" · версия "+result.current.slice(0,12));
      if(result.added){
        const report=await importAnimations(root,result.current,client,console.log);
        if(report.issues.length)process.exitCode=2;
      }
    }catch(error){console.error(error.message);process.exitCode=1;}
  }else if(process.argv[2]==="--batch"){
    const started=performance.now();
    try{
      const report=await importBatch(root,root,process.env.L2_EDITOR_IMPORT_ROOT,process.argv[3],console.log);
      const reasons={
        "unsupported graph":"Неподдерживаемая схема материала",
        "unsupported shader settings":"Неподдерживаемые параметры шейдера",
        "direct alpha":"Текстура с альфа-каналом без режима прозрачности",
        "missing AlphaRef":"Не задан порог AlphaRef",
        "missing slot":"Нет ссылки в секции",
        "unsupported texture format":"Неподдерживаемый формат текстуры",
        "unsupported texture dimensions":"Неподдерживаемый размер текстуры"
      };
      const lines=report.rejected.map(r=>r.path+" → "+(r.input??r.asset)+" · "+(reasons[r.reason]??r.reason));
      const summary=[
        "Готово "+(report.ready+report.added)+" из "+report.total+" · новых "+report.added+
        " · ранее готовых "+report.ready+" · без материалов "+lines.length,
        "Разобрано пакетов "+report.packages+" · обработано ресурсов "+report.decoded+" · собрано файлов "+report.built,
        "За "+((performance.now()-started)/1000).toFixed(2)+" с · версия "+report.revision.slice(0,12)
      ];
      console.log([...summary,...lines].join("\n"));
      if(lines.length)process.exitCode=2;
    }catch(error){console.error("Импорт материалов прерван · "+error.message);process.exitCode=1;}
  }else if(process.argv[2]==="--surfaces"){
    try{
      const revision=importSurfaces(root,root,process.env.L2_EDITOR_IMPORT_ROOT,process.argv[3],process.argv[4]);
      console.log("Материалы модели готовы · версия "+revision.slice(0,12));
    }catch(error){console.error(error.message);process.exitCode=1;}
  }else{
    throw Error("Неизвестная операция библиотеки");
  }
}
