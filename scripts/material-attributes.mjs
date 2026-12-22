import {exportFile} from "./export-temp.mjs";
// Supplemental attributes are tied to the immutable mesh/texture snapshot.
import fs from "node:fs";
import {materialOp} from "./texture-levels.mjs";
import {scanPackage} from "../tools/l2-world-extractor/materials/package-tables.mjs";
import {pathToFileURL} from "node:url";
import path from "node:path";
import {createHash} from "node:crypto";
import {clientRoot,clientFile} from "./client-sources.mjs";
import {openRanges,streamAttributes,streamGraph} from "./package-ranges.mjs";

const hash=b=>createHash("sha256").update(b).digest("hex");
const folder=root=>path.join(root,"content/.registry/attributes");
function check(ok){if(!ok)throw Error("Проверьте источник, версию библиотеки и потоки модели");}
export function colors(root,digest){
  check(/^[a-f0-9]{64}$/.test(digest));
  const bytes=fs.readFileSync(path.join(folder(root),digest+".bgra"));
  check(bytes.length<=262144&&hash(bytes)===digest);
  return bytes;
}
export function applyAttributes(root,revision,assets){
  check(/^[a-f0-9]{64}$/.test(revision));
  const flags=path.join(folder(root),revision+".billboards.json");
  const file=path.join(folder(root),revision+".json");
  const doc=fs.existsSync(file)?JSON.parse(fs.readFileSync(file)):null;
  const boards=assets.length&&fs.existsSync(flags)?JSON.parse(fs.readFileSync(flags)):null;
  if(!doc&&!boards)return {};
  const entries=assets.filter(a=>boards&&a.kind==="mesh"||
    ["Engine.Cubemap","Engine.MaterialSequence","Fire.FireTexture","Fire.WetTexture"].includes(a.classPath))
    .map(({id,kind,classPath,billboard})=>({id,kind,classPath,billboard}));
  const patches=materialOp("attributes",entries,doc,boards,revision);
  for(const a of assets){
    const patch=patches[a.id];
    if(!patch)continue;
    if(patch.ir)patch.ir={...a.ir,...patch.ir};
    Object.assign(a,patch);
  }
  return doc?.meshes??{};
}

export function readSequence(bytes,names,resolve){
  const steps=materialOp("sequence",names,bytes.toString("hex"))
    .map(([ref,seconds,action])=>({targetId:resolve(ref),seconds,action}));
  if(steps.length&&steps.every(s=>s.targetId))return steps;
}

function payload(data,obj){
  check(Number.isSafeInteger(obj.offset)&&obj.offset>=0&&Number.isSafeInteger(obj.size)&&obj.size>=0&&obj.offset+obj.size<=data.length);
  return data.subarray(obj.offset,obj.offset+obj.size).toString("hex");
}
export function readRamp(data,names,obj){
  if(obj?.classPath==="Engine.Palette")return materialOp("ramp",names,payload(data,obj))??undefined;
}

export function sourceAttributes(assets,client){
  const byRef=new Map(),textures=new Map(),sequences={},procedural={};
  for(const a of assets){
    const key=a.packageHash+":"+a.ref;
    if(a.kind==="texture"||a.kind==="material")byRef.set(key,a.id);
    if(a.kind==="texture"&&a.surface?.digest)textures.set(key,a.id);
  }
  const roots=assets.filter(a=>["Engine.MaterialSequence","Fire.FireTexture","Fire.WetTexture"].includes(a.classPath));
  for(const [file,list] of Object.entries(Object.groupBy(roots,a=>a.file))){
    let raw;
    const pkg=scanPackage(fs.readFileSync(clientFile(file,client)),file.split("/").at(-1),
      {textureMetadata:false,onPackage:p=>raw=p});
    for(const a of list){
      if(pkg.sha256!==a.packageHash)throw Error("Изменился пакет "+file);
      if(a.classPath==="Engine.MaterialSequence"){
        const hex=a.ir.tags.find(t=>t.name==="SequenceItems")?.hex;
        if(!hex)continue;
        const steps=readSequence(Buffer.from(hex,"hex"),raw.names,ref=>byRef.get(a.packageHash+":"+ref));
        if(steps)sequences[a.id]=steps;
        continue;
      }
      const obj=raw.exports[a.ref-1];
      if(obj?.classPath!==a.classPath||obj.path!==a.path)continue;
      const fields=materialOp("effects",raw.names,payload(raw.data,obj));
      if(a.classPath==="Fire.WetTexture"){
        const source=textures.get(a.packageHash+":"+fields.SourceTexture);
        if(source)procedural[a.id]={source};
      }else{
        const ramp=readRamp(raw.data,raw.names,raw.exports[fields.Palette-1]);
        if(!ramp)continue;
        const params={};
        for(const name of ["RenderHeat","FX_Heat","FX_Area","FX_Frequency","FX_Phase","SparkType"])
          if(fields[name]!==undefined)params[name]=fields[name];
        procedural[a.id]={ramp,params};
      }
    }
  }
  return {sequences,procedural};
}

// Snapshots created before billboard import keep their original IDs, geometry
// and placements. Ask the same Rust graph reader for just the mesh roots.
async function recoverBillboards(root,revision,client,assets,verify,progress){
  const targets=assets.filter(a=>a.kind==="mesh"&&a.working&&a.billboard===undefined);
  const file=path.join(folder(root),revision+".billboards.json");
  if(!targets.length)return;
  const groups=Object.entries(Object.groupBy(targets,a=>a.file));
  const ids=[];
  for(let i=0;i<groups.length;i+=16){
    const files=[],expected=new Map();
    try{
      for(const [file,list] of groups.slice(i,i+16)){
        const name=clientFile(file,client);
        const source=openRanges(name,file,fs.statSync(name).size);
        files.push({source,file,roots:list.map(a=>a.ref+":@").join(";")});
        for(const a of list){
          check(a.packageHash===source.hash);
          expected.set(a.packageHash+":"+a.ref,a);
        }
      }
      const report=await streamGraph(path.join(root,".local/editor-tools/asset-index.exe"),files);
      for(const row of report.assets){
        const key=row.packageHash+":"+row.ref;
        const a=expected.get(key);
        check(a&&a.path===row.path&&row.kind==="mesh"&&typeof row.billboard==="boolean");
        if(row.billboard)ids.push(a.id);
        expected.delete(key);
      }
      check(!expected.size);
    }finally{for(const {source} of files)source.close();}
    progress("Билборды USX · пакетов "+Math.min(i+16,groups.length)+" / "+groups.length);
  }
  verify();
  exportFile(root,file,JSON.stringify({schema:1,revision,ids}));
  return ids.length;
}

export async function importAttributes(root,revision,client,progress=()=>{}){
  const {snapshot}=await import("./content-tree.mjs");
  const db=path.join(root,"content/.registry"),dir=folder(root);
  const verify=()=>check(client&&client===clientRoot(root)&&/^[a-f0-9]{64}$/.test(revision)&&
    JSON.parse(fs.readFileSync(path.join(db,"registry.json"))).current===revision);
  verify();
  const {assets}=snapshot(root,revision);
  const ids=new Set(assets.filter(a=>a.classPath==="Engine.VertexColor").map(a=>a.id));
  for(let count=-1;count!==ids.size;){
    count=ids.size;
    for(const a of assets)if(a.kind==="material"&&a.links.some(l=>ids.has(l.targetId)))ids.add(a.id);
  }
  const targets=assets.filter(a=>a.classPath==="Engine.Cubemap"||
    a.kind==="mesh"&&a.working?.digest&&a.links.some(l=>ids.has(l.targetId)));
  const textures=new Map(assets.filter(a=>a.kind==="texture"&&a.surface?.digest).map(a=>[a.packageHash+":"+a.ref,a]));
  const cubes={},meshes={},missing=[];
  fs.mkdirSync(dir,{recursive:true});
  const {sequences,procedural}=sourceAttributes(assets,client);
  const recovered=await recoverBillboards(root,revision,client,assets,verify,progress);
  const billboards=assets.filter(a=>a.kind==="mesh"&&a.billboard===true).length+(recovered??0);
  let done=0;
  for(const [file,list] of Object.entries(Object.groupBy(targets,a=>a.file))){
    const name=clientFile(file,client),stat=name&&fs.statSync(name);
    check(stat?.isFile());
    const source=openRanges(name,file,stat.size);
    try{
      check(list.every(a=>a.packageHash===source.hash));
      for(let i=0;i<list.length;i+=128){
        const block=list.slice(i,i+128);
        const {objects}=await streamAttributes(path.join(root,".local/editor-tools/asset-index.exe"),path.parse(file).name,source,block);
        check(objects.length===block.length);
        for(const [j,row] of objects.entries()){
          const a=block[j];
          check(a.ref===row.ref);
          if(row.faces){
            const faces=row.faces.map(ref=>textures.get(source.hash+":"+ref)?.id);
            if(faces.length===6&&faces.every(Boolean))cubes[a.id]=faces;
            else missing.push(a.id);
          }else{
            check(row.vertices===a.working.vertices);
            const data=source.read(row.offset,row.vertices*4),digest=hash(data);
            const dest=path.join(dir,digest+".bgra");
            if(!fs.existsSync(dest))exportFile(root,dest,data);
            else check(hash(fs.readFileSync(dest))===digest);
            meshes[a.id]=digest;
          }
        }
      }
    }finally{source.close();}
    progress("Потоки материалов · "+(done+=list.length)+" / "+targets.length);
  }
  verify();
  exportFile(root,path.join(dir,revision+".json"),JSON.stringify({schema:1,revision,cubes,meshes,sequences,procedural,missing}));
  return {billboards,cubes:Object.keys(cubes).length,meshes:Object.keys(meshes).length,missing};
}

if(process.argv[1]&&pathToFileURL(process.argv[1]).href===import.meta.url){
try{
  const {cubes,meshes,missing,billboards}=await importAttributes(process.cwd(),process.argv[2],process.env.L2_EDITOR_IMPORT_ROOT,console.log);
  console.log("Цвет вершин · "+meshes+" моделей, билбордов · "+billboards+", Cubemap · "+cubes+", неполных карт · "+missing.length);
  if(missing.length)process.exitCode=2;
}catch(error){console.error(error.message);process.exitCode=1;}
}
