// Storage for immutable editor snapshots and their generated files.
// A single atomic pointer selects all resource types and the matching build.
import fs from "node:fs";
import path from "node:path";
import {createHash,randomUUID} from "node:crypto";
import {spawnSync} from "node:child_process";
import {texture2D} from "./terrain-mips.mjs";
import {readSurfaces} from "./mesh-surfaces.mjs";
import {glbProfile} from "../web/static-glb.mjs";

const hash=b=>createHash("sha256").update(b).digest("hex");
const digest=/^[a-f0-9]{64}$/;
const key=/^[a-f0-9]{16}$/;
const json=value=>Buffer.from(JSON.stringify(value));
function check(ok,reason="Повреждён реестр ресурсов"){
  if(!ok)throw Error(reason);
}
export const meshFolder=root=>path.join(root,"content/meshes");
const pointer=root=>path.join(root,"content/registry.json");
const legacy=root=>path.join(root,"data/static-mesh");
const versionFile=(root,id)=>path.join(root,"content/versions",id+".json");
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

function publish(root,assets,imports,outputs){
  validate(assets);
  const runtime=assets.map(({id,kind,dependencies})=>{
    const output=outputs.get(id);
    if(!output)return {id,kind,dependencies};
    const {file,sha256,bytes}=output;
    check(digest.test(sha256)&&Number.isSafeInteger(bytes)&&bytes>0&&
      /^[a-z]+\/[a-f0-9]{64}\.[a-z0-9]+$/.test(file)&&file.split("/")[1].startsWith(sha256));
    return {id,kind,dependencies,file,sha256,bytes};
  });
  const bytes=json({schema:1,assets:runtime}),build=hash(bytes);
  store(buildFile(root,build),bytes,build,true);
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

// Compatibility projection for the GLB downloader and the dependency inspector.
export function libraryCatalog(root,revision){
  const index=history(root);
  if(!index){
    if(revision)throw Error("Нет такой версии");
    const file=path.join(legacy(root),"catalog.json");
    return fs.existsSync(file)?JSON.parse(fs.readFileSync(file)):{schema:1,models:[]};
  }
  revision??=index.current;
  check(index.versions.includes(revision),"Нет такой версии");
  const {assets,imports,build}=snapshot(root,revision);
  const runtime=fs.existsSync(buildFile(root,build))?JSON.parse(verified(buildFile(root,build),build)):null;
  const files=new Map(runtime?.assets.map(a=>[a.id,a]));
  const {issues=0,models:order=[],ids,...report}=imports.staticMesh??{};
  const byId=new Map(assets.map(a=>[a.id,a]));
  const models=order.map(id=>{
    const mesh=byId.get(id),file=files.get(id);
    check(mesh?.kind==="mesh"&&mesh.working?.assetId===id);
    if(!runtime)return mesh.working;
    check(digest.test(file?.sha256));
    const game={digest:file.sha256,bytes:file.bytes};
    if(mesh.surface)game.surfaces=bindings(mesh,byId,files);
    return {...mesh.working,game};
  });
  return {schema:1,models,...report,registry:{schema:1,issues,assets:assets.map(({working,surface,...a})=>a)},
    revision,current:index.current,versions:index.versions};
}

export function glbFolder(root){
  return fs.existsSync(pointer(root))?meshFolder(root):legacy(root);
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
    frame(Buffer.from([m.path,m.assetId,m.vertices,m.triangles*3,...slots].join("\t")));
    frame(b.subarray(bin));
    const {game,...working}=m;
    asset.working=working;
  }
  const exe=path.resolve(root,"data/editor-tools/asset-index.exe");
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


function writeSurfaces(root,assets,outputs){
  for(const a of assets){
    const s=a.surface;
    if(!s||a.kind==="mesh")continue;
    let bytes,folder,ext;
    if(s.type==="texture"){
      check(digest.test(s.digest));
      const pixels=verified(path.join(root,"content/textures",s.digest+".rgba"),s.digest);
      let w=s.width,h=s.height,offset=0;
      const levels=[];
      check(w<=2048&&h<=2048&&s.levels>0&&s.levels<=16);
      for(let i=0;i<s.levels;i++){
        const size=4*w*h;
        levels.push({w,h,pixels:pixels.subarray(offset,offset+size)});
        offset+=size;
        w=Math.max(1,w>>1);h=Math.max(1,h>>1);
      }
      check(offset===pixels.length,"Размер текстуры изменился");
      bytes=texture2D(levels);
      folder="textures";ext="ktx2";
    }else{
      check(s.type==="mask"&&s.doubleSided===true&&Number.isInteger(s.alphaRef)&&s.alphaRef>=0&&s.alphaRef<=255&&
        a.dependencies.length===1&&a.dependencies[0]===s.texture,"Неверное описание листвы");
      bytes=json({schema:1,...s});
      folder="materials";ext="json";
    }
    const sha256=hash(bytes),file=folder+"/"+sha256+"."+ext;
    store(path.join(root,"assets",file),bytes,sha256,true);
    outputs.set(a.id,{file,sha256,bytes:bytes.length});
  }
}

function bindings(mesh,byId,files){
  if(!mesh.surface)return;
  return mesh.surface.slots.map(slot=>{
    const id=mesh.links[slot].targetId;
    const resource=byId.get(id);
    const masked=resource.kind==="material";
    const texture=masked?resource.surface.texture:id;
    const file=files.get(texture);
    check(file?.kind==="texture"&&digest.test(file.sha256),"Нет сборки текстуры");
    const entry={slot,id,texture,digest:file.sha256};
    if(masked){
      const material=files.get(id);
      check(digest.test(material?.sha256));
      entry.material=material.sha256;
    }
    return entry;
  });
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
  for(const [key,{pixels,...surface}] of result){
    if(pixels){
      surface.digest=hash(pixels);
      store(path.join(workspace,"content/textures",surface.digest+".rgba"),pixels,surface.digest);
    }
    byId.get(key).surface=surface;
  }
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
      const id=mesh.links[slot]?.targetId;
      const entry=matching.get(id);
      if(!entry)return false;
      keep.add(id);
      if(entry.type==="texture")return true;
      keep.add(entry.texture);
      return matching.get(entry.texture)?.type==="texture";
    });
    if(ok)for(const id of keep)current.get(id).surface=matching.get(id);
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

function rebuildSnapshot(root,workspace,{assets,imports}){
  const records=new Map(assets.map(a=>[a.id,a]));
  check(imports.staticMesh,"Сначала экспортируйте модели");
  const {models:order,ids,...report}=imports.staticMesh;
  const models=order.map(id=>records.get(id).working);
  const owned=ids?ids.map(id=>records.get(id)):assets;
  for(const a of owned)delete a.working;
  const outputs=compile(root,workspace,models,validate(assets));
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
