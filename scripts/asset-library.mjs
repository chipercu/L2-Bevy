import {placementFile} from "./placement-file.mjs";
import {exportTemp} from "./export-temp.mjs";
// Storage for immutable editor snapshots and their generated files.
// A single atomic pointer selects all resource types and the matching build.
import {applyAttributes} from "./material-attributes.mjs";
import fs from "node:fs";
import path from "node:path";
import {createHash,randomUUID} from "node:crypto";
import {spawnSync} from "node:child_process";
import {runBatch,verifySources} from "./asset-batch.mjs";
import {readSurfaces,shaderSurface,unassigned,directMode,maskThreshold} from "./mesh-surfaces.mjs";
import {decodeLevels,workingKtx,levelFile,readLevels,storeLevels,promoteLevels,textureDir} from "./texture-levels.mjs";
import {syncTree} from "./content-tree.mjs";
import {glbProfile} from "../web/static-glb.mjs";

const hash=b=>createHash("sha256").update(b).digest("hex");
const digest=/^[a-f0-9]{64}$/;
const key=/^[a-f0-9]{16}$/;
const json=value=>Buffer.from(JSON.stringify(value));
function check(ok,reason="Повреждён реестр ресурсов"){
  if(!ok)throw Error(reason);
}
export const meshFolder=root=>path.join(root,"content/.registry/meshes");
const pointer=root=>path.join(root,"content/.registry/registry.json");
const legacy=root=>path.join(root,"data/static-mesh");
const versionFile=(root,id)=>path.join(root,"content/.registry/versions",id+".json");
const buildFile=(root,id)=>path.join(root,"assets/registry",id+".json");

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

function store(file,bytes,id,generated=false){
  if(!fs.existsSync(file))atomic(file,bytes);
  else if(generated&&fs.lstatSync(file).isFile()&&hash(fs.readFileSync(file))!==id)atomic(file,bytes);
  verified(file,id);
}

function history(root){
  if(fs.existsSync(path.join(root,"content/registry.json")))throw Error("Выполните node scripts/migrate-content.mjs для перехода на новые папки Content");
  if(!fs.existsSync(pointer(root)))return null;
  const index=JSON.parse(fs.readFileSync(pointer(root)));
  check(index.schema===1&&Array.isArray(index.versions)&&index.versions.every(v=>digest.test(v))&&
    index.versions.includes(index.current));
  return index;
}

function validate(assets){
  const byId=new Map(assets.map(a=>[a.id,a]));
  check(byId.size===assets.length,"Повтор AssetId");
  for(const a of assets){
    check(key.test(a.id)&&typeof a.kind==="string"&&typeof a.path==="string"&&Array.isArray(a.links));
    const deps=new Set();
    for(const link of a.links)if(link.targetId!==undefined){
      const target=byId.get(link.targetId);
      check(target&&target.path.toLowerCase()===link.path.toLowerCase(),"Нет связи "+a.id);
      deps.add(link.targetId);
    }
    check(JSON.stringify([...deps].sort())===JSON.stringify(a.dependencies),"Различаются зависимости "+a.id);
  }
  return byId;
}

function snapshot(root,revision){
  const data=JSON.parse(verified(versionFile(root,revision),revision));
  check(data.schema===1&&digest.test(data.build));
  validate(data.assets);
  return data;
}

function writeBuild(root,assets,outputs,expected){
  const exe=fileURLToPath(new URL("../.local/editor-tools/asset-index.exe",import.meta.url));
  const graph=assets.map(({id,kind,path,links,dependencies})=>({id,kind,path,links,dependencies}));
  const result=spawnSync(exe,["--asset-manifest"],{
    input:json([graph,Object.fromEntries(outputs)]),windowsHide:true,maxBuffer:256*1024*1024
  });
  if(result.error)throw result.error;
  if(result.status!==0)throw Error(result.stderr.toString()||"Ошибка сборки манифеста");
  const bytes=result.stdout;
  const header=Buffer.from('{"schema":1,"assets":[');
  check(bytes.subarray(0,header.length).equals(header),"Пересоберите asset-index.exe");
  const build=hash(bytes);
  if(expected)check(build===expected,"Generated manifest differs from Content: "+build);
  store(buildFile(root,build),bytes,build,true);
  return build;
}

function publish(root,assets,imports,outputs){
  const build=writeBuild(root,assets,outputs);
  const doc=json({schema:1,assets,imports,build}),current=hash(doc);
  store(versionFile(root,current),doc,current);
  const index=history(root);
  if(index?.current!==current){
    const versions=[current,...(index?.versions??[]).filter(v=>v!==current)];
    atomic(pointer(root),json({schema:1,current,versions}));
  }
  return current;
}

// Replace one import as a unit. Other collections retain their working
// records and generated files. Shared IDs have one owner and many readers.
export function publishCollection(root,name,records,report,outputs=new Map()){
  check(/^[a-z][a-zA-Z0-9]{0,63}$/.test(name));
  const index=history(root);
  const previous=index&&snapshot(root,index.current);
  const imports={...previous?.imports};
  const assets=[...records],files=new Map(outputs);
  const incoming=new Set(records.map(a=>a.id));
  check(!Object.hasOwn(report,"ids"),"Список ID назначает реестр");
  check([...outputs.keys()].every(id=>incoming.has(id)));
  if(previous){
    const retained=new Set();
    for(const [group,info] of Object.entries(imports)){
      if(group===name)continue;
      // A single importer implicitly owns every record in its snapshot.
      info.ids??=previous.assets.map(a=>a.id);
      for(const id of info.ids)retained.add(id);
    }
    if(retained.size){
      assets.push(...previous.assets.filter(a=>retained.has(a.id)));
      const built=JSON.parse(verified(buildFile(root,previous.build),previous.build));
      for(const {id,file,sha256,bytes} of built.assets){
        if(retained.has(id)&&file)files.set(id,{file,sha256,bytes});
      }
    }
  }
  imports[name]={...report};
  if(Object.keys(imports).length>1){
    imports[name].ids=[...incoming].sort();
    assets.sort((a,b)=>a.id<b.id?-1:a.id>b.id?1:0);
  }
  return publish(root,assets,imports,files);
}

// Validate both the source revision and the working/runtime files before
// reporting a direct match. Dependency checks belong to the import planner.
export function planLibrary(root){
  const revision=history(root)?.current;
  const entries=new Map();
  if(!revision)return {revision:null,entries};
  const {assets,build}=snapshot(root,revision);
  const file=buildFile(root,build);
  const outputs=new Map((fs.existsSync(file)?JSON.parse(verified(file,build)).assets:[]).map(a=>[a.id,a]));
  const checked=new Map();
  function intact(base,relative,id){
    if(!digest.test(id)||typeof relative!=="string"||!relative.includes("/"+id+"."))return false;
    const file=path.join(root,base,relative);
    if(!checked.has(file)){
      try{verified(file,id);checked.set(file,true);}
      catch{checked.set(file,false);}
    }
    return checked.get(file);
  }
  function texture(s){
    if(!s)return;
    try{return hash(workingKtx(textureDir(root),s));}catch{return;}
  }
  for(const a of assets){
    if(!["mesh","material","texture"].includes(a.kind))continue;
    const out=outputs.get(a.id);
    const id=a.kind==="mesh"?a.working?.digest:a.surface?.digest;
    const image=a.kind==="texture"&&texture(a.surface);
    const working=a.kind==="material"?!!a.surface:a.kind==="mesh"?
      intact("content/.registry","meshes/"+id+".glb",id):!!image;
    const built=!!out?.file&&/^[a-z]+\/[a-f0-9]{64}\.[a-z0-9]+$/.test(out.file)&&
      (a.kind==="texture"?image===out.sha256:intact("assets",out.file,out.sha256));
    entries.set(a.qualified?'@'+a.id:a.path.toLowerCase(),{file:a.file,ref:a.ref,classPath:a.classPath,hash:a.packageHash,
      palette:a.surface?.palette,
      state:working&&built?"verified":a.surface||a.working?"repair":"registered"});
  }
  return {revision,entries};
}

// Compatibility projection for the GLB downloader and the dependency inspector.
export function libraryCatalog(root,revision,{textures=false}={}){
  const index=history(root);
  if(!index){
    if(revision)throw Error("Нет такой версии");
    return {schema:1,models:[]};
  }
  revision??=index.current;
  check(index.versions.includes(revision),"Нет такой версии");
  const {assets,imports,build}=snapshot(root,revision);
  const colors=applyAttributes(root,revision,assets);
  const runtime=fs.existsSync(buildFile(root,build))?JSON.parse(verified(buildFile(root,build),build)):null;
  const files=new Map(runtime?.assets.map(a=>[a.id,a]));
  const {issues=0,models:order=[],ids,...report}=imports.staticMesh??{};
  const byId=new Map(assets.map(a=>[a.id,a]));
  const models=order.map(id=>{
    const mesh=byId.get(id),file=files.get(id);
    check(mesh?.kind==="mesh"&&mesh.working?.assetId===id);
    if(!runtime)return mesh.billboard===true?{...mesh.working,billboard:true}:mesh.working;
    check(digest.test(file?.sha256));
    const game={digest:file.sha256,bytes:file.bytes};
    if(mesh.billboard===true)game.billboard=true;
    if(colors[id])game.colors=colors[id];
    if(mesh.surface)game.surfaces=bindings(mesh,byId,files);
    return {...mesh.working,game};
  });
  return {schema:1,models,...report,registry:{schema:1,issues,assets:assets.map(({working,surface,...a})=>textures&&a.kind==="texture"&&surface?{...a,surface}:a)},
    revision,current:index.current,versions:index.versions};
}

export function glbFolder(root){
  return meshFolder(root);
}

function compile(root,workspace,models,byId){
  const frames=[],outputs=new Map();
  function frame(buffer){
    const length=Buffer.alloc(4);
    length.writeUInt32LE(buffer.length);
    frames.push(length,buffer);
  }
  for(const m of models){
    const asset=byId.get(m.assetId);
    check(asset?.kind==="mesh"&&asset.path===m.path&&asset.packageHash===m.packageHash&&asset.ref===m.ref&&
      digest.test(m.digest)&&!asset.working,"Неверная привязка GLB");
    const b=verified(path.join(meshFolder(workspace),m.digest+".glb"),m.digest);
    const {mesh,bin,doc}=glbProfile(Uint8Array.from(b).buffer,m);
    const sections=mesh.extras.sections;
    check(sections.length===asset.links.length&&!m.path.includes("\t"));
    let primitive=0;
    const slots=sections.map((s,i)=>{
      const link=asset.links[i];
      check(s.slot===i&&link.slot===i&&(link.ref??null)===(s.material.ref??null)&&
        (link.path??null)===(s.material.path??null),"Различаются слоты GLB");
      if(s.faces){
        const part=mesh.primitives[primitive++];
        check(part?.extras.sourceSlot===i&&doc.accessors[part.indices].count===s.faces*3);
      }
      return [s.first,s.faces*3,link.targetId??""].join(",");
    });
    check(primitive===mesh.primitives.length);
    const identity=asset.qualified?[m.path,asset.packageHash,asset.ref].join("\0"):m.path;
    frame(Buffer.from([identity,m.assetId,m.vertices,m.triangles*3,...slots].join("\t")));
    frame(b.subarray(bin));
    const {game,...working}=m;
    asset.working=working;
  }
  const exe=path.resolve(root,".local/editor-tools/asset-index.exe");
  const result=spawnSync(exe,["--compile-meshes"],{windowsHide:true,timeout:60000,
    input:Buffer.concat([...frames,Buffer.alloc(4)]),maxBuffer:64*1024*1024});
  if(result.error)throw result.error;
  check(result.status===0,"Сборка Rust · "+result.stderr.toString().trim());
  const out=result.stdout;
  let offset=0;
  for(const m of models){
    const n=out.readUInt32LE(offset);
    offset+=4;
    const bytes=out.subarray(offset,offset+n);
    check(bytes.length===n&&bytes.toString("ascii",0,4)==="L2M1"&&bytes.readBigUInt64LE(4)===BigInt("0x"+m.assetId));
    offset+=n;
    const sha256=hash(bytes),file="meshes/"+sha256+".l2m";
    store(path.join(workspace,"assets",file),bytes,sha256,true);
    outputs.set(m.assetId,{file,sha256,bytes:n});
  }
  check(offset===out.length);
  return outputs;
}


function writeSurfaces(root,assets,outputs,byId=new Map(assets.map(a=>[a.id,a])),checkDisk){
  for(const a of assets){
    const s=a.surface;
    if(!s||a.kind==="mesh")continue;
    checkDisk?.();
    let bytes,folder,ext;
    if(s.type==="texture"){
      check(digest.test(s.digest));
      bytes=workingKtx(textureDir(root),s);
      folder="textures";ext="ktx2";
    }else{
      const textureRef=a.links.find(l=>l.property===(s.type==="finalBlend"?"Material":"Diffuse"))?.ref;
      const normalized=shaderSurface(a,{...s,textureRef},byId);
      check(JSON.stringify(normalized)===JSON.stringify(s),"Неверное описание материала");
      bytes=json({schema:1,...s});
      folder="materials";ext="json";
    }
    const sha256=hash(bytes),file=folder+"/"+sha256+"."+ext;
    // Local textures already have the requested bytes in Content.
    if(s.type!=="texture")store(path.join(root,"assets",file),bytes,sha256,true);
    outputs.set(a.id,{file,sha256,bytes:bytes.length});
  }
}

// Fill only catalogued images without a payload. Decode and validate the whole
// set before publishing. Existing models, edits and runtime outputs are reused.
export async function fillTextures(root,client,revision,progress=()=>{},verify=()=>{}){
  const index=history(root);
  check(revision&&revision===index?.current,"Изменилась версия библиотеки");
  const state=snapshot(root,revision),byId=new Map(state.assets.map(a=>[a.id,a]));
  const missing=state.assets.filter(a=>a.kind==="texture"&&
    (!a.surface||!fs.existsSync(levelFile(textureDir(root),a.surface))));
  if(!missing.length)return {current:revision,added:0};
  const generated=JSON.parse(verified(buildFile(root,state.build),state.build));
  const outputs=new Map(generated.assets.filter(a=>a.file).map(a=>[a.id,a]));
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
  const current=publish(root,state.assets,state.imports,outputs);
  let updated=false;
  try{
    if(placements?.revision===revision){
      atomic(report,json({...placements,revision:current}));
      updated=true;
    }
    syncTree(root);
  }catch(error){
    if(history(root).current===current){
      atomic(pointer(root),json(index));
      if(updated)atomic(report,saved);
    }
    throw error;
  }
  return {current,added:missing.length,packages};
}

export function worldSources(root,revision){
  check(digest.test(revision));
  return snapshot(root,revision).assets;
}

export function meshInputs(root,revision){
  const {assets,build}=snapshot(root,revision);
  const files=new Map(JSON.parse(verified(buildFile(root,build),build)).assets.map(a=>[a.id,a]));
  applyAttributes(root,revision,assets);
  return {byId:new Map(assets.map(a=>[a.id,a])),files};
}

function bindings(mesh,byId,files){
  return mesh.surface?.slots.map(slot=>slotSurface(mesh,slot,byId,files));
}

export function slotSurface(mesh,slot,byId,files){
  if(unassigned(mesh.links[slot]))return {slot,empty:true,preview:"unassigned"};
  const id=mesh.links[slot].targetId;
  const resource=byId.get(id);
  const shader=resource.kind==="material";
  const texture=shader?resource.surface.texture:id;
  const file=files.get(texture);
  check(file?.kind==="texture"&&digest.test(file.sha256),"Нет сборки текстуры");
  const entry={slot,id,texture,digest:file.sha256};
  if(!shader&&resource.surface.hasAlpha){
    const mode=directMode(resource);
    check(["blend","rgb","cutout"].includes(mode),"Нет режима прямой текстуры");
    if(mode==="cutout")entry.alphaRef=maskThreshold(resource);
    entry.preview={blend:"textureAlpha",rgb:"textureRgb",cutout:"textureCutout"}[mode];
  }
  if(shader){
    if(resource.surface.type!=="mask")entry.preview=resource.surface.type;
    if(entry.preview==="layerPreview")entry.mode=resource.surface.mode;
    else if(resource.surface.outputBlending===1)entry.mode="cutout";
    const material=files.get(id);
    check(digest.test(material?.sha256));
    entry.material=material.sha256;
  }
  return entry;
}

export function importSurfaces(root,workspace,client,revision,id){
  const index=history(workspace);
  check(index&&index.current===revision,"Версия изменилась. Обновите библиотеку.");
  const state=snapshot(workspace,revision);
  const byId=validate(state.assets),mesh=byId.get(id);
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
  const previous=snapshot(root,index.current);
  const current=new Map(assets.map(a=>[a.id,a]));
  const matching=new Map();
  for(const old of previous.assets){
    const next=current.get(old.id);
    if(old.surface&&next&&next.packageHash===old.packageHash&&next.ref===old.ref&&
       JSON.stringify(next.links)===JSON.stringify(old.links))matching.set(old.id,old.surface);
  }
  for(const mesh of assets){
    const surface=matching.get(mesh.id);
    if(mesh.kind!=="mesh"||!surface)continue;
    const keep=new Set([mesh.id]);
    const ok=surface.slots.every(slot=>{
      if(unassigned(mesh.links[slot]))return true;
      const id=mesh.links[slot]?.targetId;
      const entry=matching.get(id);
      if(!entry)return false;
      keep.add(id);
      if(entry.type==="texture")return true;
      keep.add(entry.texture);
      return matching.get(entry.texture)?.type==="texture";
    });
    if(ok)for(const id of keep){
      const next=current.get(id),entry=matching.get(id);
      if(!next.surface&&entry.type==="texture"&&entry.format!=="G16"&&next.ir&&!entry.hasAlpha){
        const pixels=readLevels(textureDir(root),entry);
        if(pixels.some((v,i)=>i%4===3&&v!==255))entry.hasAlpha=true;
      }
      next.surface=entry;
    }
  }
}

export function publishMeshes(root,workspace,catalog){
  const {schema,models,registry,errors,warnings,unlinked}=catalog;
  const report={errors,warnings,unlinked};
  check(schema===1&&registry?.schema===1&&models.length>0);
  const assets=registry.assets.map(a=>({...a}));
  const byId=validate(assets);
  check(assets.filter(a=>a.kind==="mesh").length===models.length,"Неполный список моделей");
  carrySurfaces(workspace,assets);
  const outputs=compile(root,workspace,models,byId);
  writeSurfaces(workspace,assets,outputs);
  return publishCollection(workspace,"staticMesh",assets,
    {...report,issues:registry.issues,models:models.map(m=>m.assetId)},outputs);
}

// Rebuild from working files alone, even if the generated index was removed.
export function rebuildLibrary(root,workspace=root){
  const index=history(workspace);
  check(index,"Сначала экспортируйте модели");
  const {current}=index;
  return rebuildSnapshot(root,workspace,snapshot(workspace,current));
}

// Restore the active build without publishing a new revision or modifying edits.
export function buildLibrary(root){
  const {current}=history(root);
  const state=snapshot(root,current);
  check(Object.keys(state.imports).length===1&&digest.test(state.build),"Unsupported Content collections");
  return rebuildSnapshot(root,root,state,state.build);
}

function rebuildSnapshot(root,workspace,{assets,imports},expected){
  const records=new Map(assets.map(a=>[a.id,a]));
  check(imports.staticMesh,"Сначала экспортируйте модели");
  const {models:order,ids,...report}=imports.staticMesh;
  const models=order.map(id=>records.get(id).working);
  const owned=ids?ids.map(id=>records.get(id)):assets;
  for(const a of owned)delete a.working;
  const byId=validate(assets),outputs=new Map();
  // The Rust compiler bounds the combined output of a single invocation.
  for(let i=0;i<models.length;){
    let end=i,size=0;
    while(end<models.length&&size<16*1024*1024)size+=models[end++].bytes;
    for(const [id,out] of compile(root,workspace,models.slice(i,end),byId))outputs.set(id,out);
    i=end;
  }
  writeSurfaces(workspace,owned,outputs);
  if(expected)return writeBuild(workspace,assets,outputs,expected);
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
  const index=history(workspace);
  check(index&&revision===index.current,"Версия изменилась. Обновите библиотеку.");
  const state=snapshot(workspace,revision);
  const byId=validate(state.assets);
  const models=state.imports.staticMesh?.models;
  check(models?.length,"Сначала экспортируйте модели.");
  const generated=JSON.parse(verified(buildFile(workspace,state.build),state.build));
  const outputs=new Map(),cached=new Map(),pending=new Map();
  for(const {id,file,sha256,bytes} of generated.assets){
    if(!file)continue;
    const a=byId.get(id);
    check(a&&/^[a-z]+\/[a-f0-9]{64}\.[a-z0-9]+$/.test(file)&&file.split("/")[1].startsWith(sha256));
    const local=path.join(workspace,"assets",file);
    if(a.kind==="mesh"){
      check(verified(local,sha256).length===bytes,"Пересоберите модели");
    }else if(a.surface){
      let alpha=false;
      if(a.kind==="texture"){
        check(digest.test(a.surface.digest));
        const image=workingKtx(textureDir(workspace),a.surface);
        check(hash(image)===sha256,"Изменился KTX2");
        alpha=a.surface.format!=="G16"&&decodeLevels(image,a.surface).slice(0,a.surface.levels).some(({pixels})=>{
          for(let i=3;i<pixels.length;i+=4)if(pixels[i]!==255)return true;
          return false;
        });
        if(alpha)a.surface.hasAlpha=true;
      }
      if(a.surface.format!=="G16")cached.set(id,alpha?2:1);
      if(a.kind!=="texture"&&(!fs.existsSync(local)||hash(fs.readFileSync(local))!==sha256))continue;
    }
    outputs.set(id,{file,sha256,bytes});
  }
  let ready=0;
  for(const id of models){
    const mesh=byId.get(id),m=mesh.working;
    check(outputs.has(id)&&digest.test(m.digest),"Пересоберите модели");
    if(mesh.surface){ready++;continue;}
    pending.set(id,null);
  }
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
    const used=new Set();
    for(const id of result.accepted){
      const mesh=byId.get(id),slots=pending.get(id);
      for(const slot of slots){
        if(unassigned(mesh.links[slot]))continue;
        const target=byId.get(mesh.links[slot].targetId);
        used.add(target.id);
        if(target.kind==="material"){
          const profile=result.results.get(target.id)??target.surface;
          check(profile?.texture,"Нет входа материала");
          used.add(profile.texture);
        }
      }
      // Keep the same field order as rebuildSnapshot for stable revision hashes.
      const {working}=mesh;
      delete mesh.working;
      mesh.surface={slots};
      mesh.working=working;
    }
    for(const key of used){
      const a=byId.get(key);
      if(cached.has(key))continue;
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
    const current=result.accepted.length?publish(workspace,state.assets,state.imports,outputs):revision;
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

import {fileURLToPath,pathToFileURL} from "node:url";
import {clientRoot} from "./client-sources.mjs";
if(process.argv[1]&&pathToFileURL(process.argv[1]).href===import.meta.url){
  const root=fileURLToPath(new URL("../",import.meta.url));
  if(process.argv[2]==="--placements"){
    try{
      const {buildPlacements}=await import("./mesh-placements.mjs");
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
  }else if(process.argv[2]==="--textures"){
    try{
      const client=clientRoot(root);
      if(!client||client!==process.env.L2_EDITOR_IMPORT_ROOT)throw Error("Проверьте активный источник");
      const result=await fillTextures(root,client,process.argv[3],console.log);
      console.log("Добавлено текстур · "+result.added+" · версия "+result.current.slice(0,12));
      if(result.added){
        const {importAnimations}=await import("./texture-animations.mjs");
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
  }else if(process.argv[2]==="--rebuild"){
    const revision=rebuildLibrary(root);
    console.log("Сборка из локальных GLB · "+revision.slice(0,12));
    console.log("Моделей · "+libraryCatalog(root).models.length);
  }else{
    throw Error("Неизвестная операция библиотеки");
  }
}
