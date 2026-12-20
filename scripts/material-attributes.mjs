// Supplemental attributes are tied to the immutable mesh/texture snapshot.
import fs from "node:fs";
import path from "node:path";
import {createHash,randomUUID} from "node:crypto";
import {clientRoot,clientFile} from "./client-sources.mjs";
import {openRanges,streamAttributes} from "./package-ranges.mjs";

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
  return doc.meshes;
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
  const cubes={},meshes={},missing=[];
  fs.mkdirSync(dir,{recursive:true});
  let done=0;
  for(const [file,list] of Object.entries(Object.groupBy(targets,a=>a.file))){
    const name=clientFile(file,client),stat=name&&fs.statSync(name);
    check(stat?.isFile());
    const source=openRanges(name,file,stat.size);
    try{
      check(list.every(a=>a.packageHash===source.hash));
      for(let i=0;i<list.length;i+=128){
        const block=list.slice(i,i+128);
        const {objects}=await streamAttributes(path.join(root,"data/editor-tools/asset-index.exe"),path.parse(file).name,source,block);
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
  fs.writeFileSync(tmp,JSON.stringify({schema:1,revision,cubes,meshes,missing}),{flag:"wx"});
  fs.renameSync(tmp,path.join(dir,revision+".json"));
  return {cubes:Object.keys(cubes).length,meshes:Object.keys(meshes).length,missing};
}
