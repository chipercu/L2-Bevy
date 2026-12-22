import path from "node:path";
import {pathToFileURL} from "node:url";
import fs from "node:fs";
import {clientRoot,clientFile} from "./client-sources.mjs";
import {openRanges,streamAnimations} from "./package-ranges.mjs";

function check(ok,msg="Неверная запись анимации"){if(!ok)throw Error(msg);}
export async function scanAnimations(root,assets,client=clientRoot(root),progress=()=>{}){
  const files=new Map(),rows=[];
  for(const a of assets){
    if(a.kind!=="texture"||!a.file||!a.packageHash)continue;
    check(!files.has(a.file)||files.get(a.file)===a.packageHash);
    files.set(a.file,a.packageHash);
  }
  let i=0;
  for(const [file,digest] of files){
    const full=clientFile(file,client),stem=path.parse(file).name;
    const stat=full&&fs.lstatSync(full,{throwIfNoEntry:false});
    check(stat?.isFile(),"Нет исходного пакета "+file);
    const source=openRanges(full,file,stat.size);
    try{
      check(source.hash===digest,"Изменился исходный пакет "+file);
      const entry=await streamAnimations(path.resolve(root,".local/editor-tools/asset-index.exe"),stem,source);
      for(const row of entry.objects)rows.push({...row,file});
    }finally{source.close();}
    if(++i%25===0||i===files.size)progress("AnimNext · "+i+" / "+files.size+" · "+rows.length+" записей");
  }
  return rows;
}

import {animationGraph} from "./texture-levels.mjs";

export function resolveAnimations(assets,rows){
  // Preserve the editor's ICU ordering for numeric names in cyclic clips.
  const textures=assets.filter(a=>a.kind==="texture").map(({id,path,file,ref,packageHash,surface})=>
    ({id,path,file,ref,packageHash,surface:surface&&{width:surface.width,height:surface.height,format:surface.format}}));
  const ids=new Map(textures.map(a=>[a.file+"#"+a.ref,a.id]));
  const rated=r=>r.min!==undefined||r.max!==undefined;
  const order=rows.map((_,i)=>i).sort((i,j)=>{
    const a=rows[i],b=rows[j];
    return Number(rated(b))-Number(rated(a))||a.path.localeCompare(b.path,"en",{numeric:true})||
      String(ids.get(a.file+"#"+a.ref)).localeCompare(ids.get(b.file+"#"+b.ref));
  });
  return animationGraph(textures,rows,order);
}
export function mergeAnimations(previous,imported){
  return animationGraph(previous,imported);
}

// Use the same tree transaction as local materials. Keep editor adjustments
// separate from the immutable links recorded in source.
export async function importAnimations(root,revision,client,progress=()=>{}){
  const {library}=await import("./material-store.mjs");
  const {syncTree,snapshot}=await import("./content-tree.mjs");
  const db=path.join(root,"content/.registry");
  const current=()=>JSON.parse(fs.readFileSync(path.join(db,"registry.json"))).current;
  check(client&&client===clientRoot(root)&&current()===revision&&/^[a-f0-9]{64}$/.test(revision),"Проверьте источник и каталог");
  const {assets}=snapshot(root,revision);
  const rows=await scanAnimations(root,assets,client,progress);
  const {clips,issues}=resolveAnimations(assets,rows);
  const old=library(root),animations=mergeAnimations(old.animations??[],clips);
  const report={revision,links:rows.filter(r=>r.next).length,clips:clips.length,
    loops:clips.filter(c=>c.loop).length,cross:rows.filter(r=>r.next<0).length,issues};
  check(client===clientRoot(root)&&current()===revision,"Источник изменился за время импорта");
  if(JSON.stringify(old.animations??[])!==JSON.stringify(animations))
    syncTree(root,null,{...old,animations,revision:old.revision+1},true);
  progress("Анимации · "+clips.length+" · циклов "+report.loops+" · проблем "+issues.length);
  return report;
}

if(process.argv[1]&&pathToFileURL(process.argv[1]).href===import.meta.url){
try{
  const report=await importAnimations(process.cwd(),process.argv[2],process.env.L2_EDITOR_IMPORT_ROOT,console.log);
  if(report.issues.length)process.exitCode=2;
}catch(error){console.error(error.message);process.exitCode=1;}
}
