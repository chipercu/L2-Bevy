// Supplemental attributes are tied to the immutable mesh/texture snapshot.
import fs from "node:fs";
import {proceduralAttributes} from "./material-procedural.mjs";
import {sequenceAttributes} from "./material-sequences.mjs";
import path from "node:path";
import {createHash,randomUUID} from "node:crypto";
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
  if(assets.length&&fs.existsSync(flags)){
    const doc=JSON.parse(fs.readFileSync(flags));
    check(doc.schema===1&&doc.revision===revision&&Array.isArray(doc.ids));
    const ids=new Set(doc.ids);
    check(ids.size===doc.ids.length);
    for(const a of assets)if(a.kind==="mesh"&&ids.delete(a.id)){
      check(a.billboard!==false);
      a.billboard=true;
    }
    check(!ids.size);
  }
  const file=path.join(folder(root),revision+".json");
  if(!fs.existsSync(file))return {};
  const doc=JSON.parse(fs.readFileSync(file));
  check(doc.schema===1&&doc.revision===revision);
  for(const a of assets)if(a.classPath==="Engine.Cubemap"&&doc.cubes[a.id]){
    const faces=doc.cubes[a.id];
    check(faces.length===6&&faces.every(id=>/^[a-f0-9]{16}$/.test(id)));
    a.kind="material";
    a.links=faces.map((targetId,i)=>({property:"Face"+i,targetId,status:"local"}));
    a.dependencies=[...new Set(faces)];
    a.ir={...a.ir,op:"cube",status:"linked",order:[...a.dependencies,a.id]};
  }
  if(doc.sequences)for(const a of assets){
    const steps=doc.sequences[a.id];
    if(a.classPath!=="Engine.MaterialSequence"||!steps)continue;
    check(steps.length>=2&&steps.length<=4&&steps.every(s=>/^[a-f0-9]{16}$/.test(s.targetId)));
    a.links=steps.map((s,i)=>({...s,property:"Step"+i,status:"local"}));
    a.dependencies=[...new Set(steps.map(s=>s.targetId))];
  }
  if(doc.procedural)for(const a of assets){
    const fx=doc.procedural[a.id];
    if(!fx)continue;
    if(a.classPath==="Fire.FireTexture"){
      check(typeof fx.ramp==="string"&&/^[a-f0-9]{2048}$/.test(fx.ramp));
      a.procedural=fx;
    }else if(a.classPath==="Fire.WetTexture"){
      check(/^[a-f0-9]{16}$/.test(fx.source));
      a.links=[{property:"SourceTexture",targetId:fx.source,status:"local"}];
      a.dependencies=[fx.source];
    }
  }
  return doc.meshes;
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
  const tmp=file+"."+randomUUID()+".tmp";
  fs.writeFileSync(tmp,JSON.stringify({schema:1,revision,ids}),{flag:"wx"});
  fs.renameSync(tmp,file);
  return ids.length;
}

export async function importAttributes(root,revision,client,progress=()=>{}){
  const db=path.join(root,"content/.registry"),dir=folder(root);
  const verify=()=>check(client&&client===clientRoot(root)&&/^[a-f0-9]{64}$/.test(revision)&&
    JSON.parse(fs.readFileSync(path.join(db,"registry.json"))).current===revision);
  verify();
  const bytes=fs.readFileSync(path.join(db,"versions",revision+".json"));
  check(hash(bytes)===revision);
  const {assets}=JSON.parse(bytes);
  const ids=new Set(assets.filter(a=>a.classPath==="Engine.VertexColor").map(a=>a.id));
  for(let count=-1;count!==ids.size;){
    count=ids.size;
    for(const a of assets)if(a.kind==="material"&&a.links.some(l=>ids.has(l.targetId)))ids.add(a.id);
  }
  const targets=assets.filter(a=>a.classPath==="Engine.Cubemap"||
    a.kind==="mesh"&&a.working?.digest&&a.links.some(l=>ids.has(l.targetId)));
  const textures=new Map(assets.filter(a=>a.kind==="texture"&&a.surface?.digest).map(a=>[a.packageHash+":"+a.ref,a]));
  const cubes={},meshes={},missing=[],sequences=sequenceAttributes(assets,client);
  fs.mkdirSync(dir,{recursive:true});
  const procedural=proceduralAttributes(assets,client);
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
            if(!fs.existsSync(dest))fs.writeFileSync(dest,data,{flag:"wx"});
            else check(hash(fs.readFileSync(dest))===digest);
            meshes[a.id]=digest;
          }
        }
      }
    }finally{source.close();}
    progress("Потоки материалов · "+(done+=list.length)+" / "+targets.length);
  }
  verify();
  const tmp=path.join(dir,randomUUID()+".tmp");
  fs.writeFileSync(tmp,JSON.stringify({schema:1,revision,cubes,meshes,sequences,procedural,missing}),{flag:"wx"});
  fs.renameSync(tmp,path.join(dir,revision+".json"));
  return {billboards,cubes:Object.keys(cubes).length,meshes:Object.keys(meshes).length,missing};
}
