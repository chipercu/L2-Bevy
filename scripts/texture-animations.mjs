import path from "node:path";
import fs from "node:fs";
import {randomUUID,createHash} from "node:crypto";
import {clientRoot,clientFile} from "./client-sources.mjs";
import {openRanges,streamAnimations} from "./package-ranges.mjs";

function check(ok,msg="Неверная запись анимации"){if(!ok)throw Error(msg);}
const hash=b=>createHash("sha256").update(b).digest("hex");
function put(file,data){
  fs.mkdirSync(path.dirname(file),{recursive:true});
  const next=file+"."+randomUUID()+".tmp";
  try{
    fs.writeFileSync(next,JSON.stringify(data),{flag:"wx"});
    fs.renameSync(next,file);
  }finally{if(fs.existsSync(next))fs.unlinkSync(next);}
}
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
    const cache=path.join(root,"target/editor-cache/texture-animations",hash(JSON.stringify([1,digest,stem]))+".json");
    const source=openRanges(full,file,stat.size);
    try{
      check(source.hash===digest,"Изменился исходный пакет "+file);
      let entry;
      if(fs.existsSync(cache))entry=JSON.parse(fs.readFileSync(cache));
      else{
        entry=await streamAnimations(path.resolve(root,".local/editor-tools/asset-index.exe"),stem,source);
        put(cache,entry);
      }
      for(const row of entry.objects)rows.push({...row,file});
    }finally{source.close();}
    if(++i%25===0||i===files.size)progress("AnimNext · "+i+" / "+files.size+" · "+rows.length+" записей");
  }
  return rows;
}

// Animation edges form a separate functional graph. A loop is a valid clip,
// never an input dependency of the material DAG.
export function resolveAnimations(assets,rows){
  const refs=new Map(),paths=new Map(),nodes=new Map(),incoming=new Set(),seen=new Set();
  const issues=[],clips=[];
  for(const a of assets)if(a.kind==="texture"){
    refs.set(a.file+"#"+a.ref,a);
    const key=a.path.toLowerCase();
    paths.set(key,paths.has(key)?null:a);
  }
  for(const r of rows){
    const a=refs.get(r.file+"#"+r.ref);
    check(a&&a.path===r.path&&!nodes.has(a.id),"Изменились данные AnimNext · "+r.path);
    const next=r.next>0?refs.get(r.file+"#"+r.next):r.next<0&&r.target?paths.get(r.target.toLowerCase()):null;
    if(r.next&&(!next||next.path.toLowerCase()!==r.target?.toLowerCase())){
      issues.push({path:r.path,target:r.target,ref:r.next,reason:"unresolved"});
      nodes.set(a.id,{a,r,broken:true});continue;
    }
    nodes.set(a.id,{a,r,next});
    if(next)incoming.add(next.id);
  }
  const rated=r=>r.min!==undefined||r.max!==undefined;
  function walk(n){
    if(seen.has(n.a.id)||!n.next)return;
    const chain=[],at=new Map();
    let cursor=n;
    while(cursor&&!at.has(cursor.a.id)){
      if(chain.length>=4096||cursor.broken){
        issues.push({path:n.a.path,reason:cursor.broken?"broken-chain":"length"});return;
      }
      at.set(cursor.a.id,chain.length);
      chain.push(cursor);
      seen.add(cursor.a.id);
      const a=cursor.next;
      cursor=a&&(nodes.get(a.id)??{a,r:{}});
    }
    // The persistent torch flame has an open AnimNext chain. Loop its
    // playback only, keeping all original links and any later edit intact.
    const torch=!cursor&&n.a.path.toLowerCase()==="fx_e_t.flameset.de_fire_0000";
    const loop=!!cursor||torch;
    const loopStart=cursor?at.get(cursor.a.id):0;
    if(chain.length<2){issues.push({path:n.a.path,reason:"self"});return;}
    const frames=chain.map(x=>x.a.id);
    const source=chain.map(({a,r})=>({id:a.id,file:a.file,packageHash:a.packageHash,ref:a.ref,
      next:r.next,target:r.target,min:r.min,max:r.max,prime:r.prime}));
    const rates=chain.filter(x=>rated(x.r));
    const r=rates[0]?.r??{};
    const flags=[];
    if(torch)flags.push("loop-playback");
    if(!rates.length)flags.push("no-rate");
    if(r.min!==r.max)flags.push("range");
    if(r.min>r.max)flags.push("inverted");
    if(rates.some(x=>x.r.min!==r.min||x.r.max!==r.max))flags.push("per-frame");
    if(chain.some(x=>x.r.prime))flags.push("prime");
    if(chain.some(x=>!x.a.surface||x.a.surface.format==="G16"))flags.push("missing-pixels");
    if(new Set(chain.map(x=>[x.a.surface?.width,x.a.surface?.height].join("x"))).size!==1)flags.push("dimensions");
    // Explicit editor policy, not an inferred engine default.
    const fps=[r.max,r.min].find(v=>v>0&&v<=240)??10;
    if(fps!==r.max&&fps!==r.min)flags.push("preview-rate");
    const first=n.a;
    const name=first.path.split(".").at(-1);
    const stem=name.replace(/[_-]?\d+$/,"");
    clips.push({schema:1,id:"anim-"+first.id,entry:first.id,name:stem||name,
      frames,fps,loop,loopStart,source,flags});
  }
  const ordered=[...nodes.values()].sort((a,b)=>Number(rated(b.r))-Number(rated(a.r))||
    a.a.path.localeCompare(b.a.path,"en",{numeric:true})||a.a.id.localeCompare(b.a.id));
  for(const n of ordered)if(!incoming.has(n.a.id))walk(n);
  for(const n of ordered)walk(n);
  return {clips,issues};
}

export function mergeAnimations(previous,imported){
  const old=new Map(previous.map(c=>[c.id,c]));
  const result=imported.map(c=>{
    const p=old.get(c.id);
    if(!p?.edited)return c;
    check(JSON.stringify(p.source)===JSON.stringify(c.source),"Изменился источник правки "+p.name);
    old.delete(c.id);
    return p;
  });
  for(const p of old.values())if(p.edited){
    check(!p.source?.length,"Изменился источник правки "+p.name);
    result.push(p);
  }
  return result;
}

// Use the same tree transaction as local materials. Keep editor adjustments
// separate from the immutable links recorded in source.
export async function importAnimations(root,revision,client,progress=()=>{}){
  const {library}=await import("./material-store.mjs");
  const {syncTree}=await import("./content-tree.mjs");
  const db=path.join(root,"content/.registry");
  const current=()=>JSON.parse(fs.readFileSync(path.join(db,"registry.json"))).current;
  check(client&&client===clientRoot(root)&&current()===revision&&/^[a-f0-9]{64}$/.test(revision),"Проверьте источник и каталог");
  const bytes=fs.readFileSync(path.join(db,"versions",revision+".json"));
  check(hash(bytes)===revision);
  const {assets}=JSON.parse(bytes);
  const rows=await scanAnimations(root,assets,client,progress);
  const {clips,issues}=resolveAnimations(assets,rows);
  const old=library(root),animations=mergeAnimations(old.animations??[],clips);
  const report={revision,links:rows.filter(r=>r.next).length,clips:clips.length,
    loops:clips.filter(c=>c.loop).length,cross:rows.filter(r=>r.next<0).length,issues};
  check(client===clientRoot(root)&&current()===revision,"Источник изменился за время импорта");
  if(JSON.stringify(old.animations??[])!==JSON.stringify(animations))
    syncTree(root,null,{...old,animations,revision:old.revision+1},true);
  put(path.join(root,"target/diagnostics/asset-export",revision.slice(0,12),"animations.json"),report);
  progress("Анимации · "+clips.length+" · циклов "+report.loops+" · проблем "+issues.length);
  return report;
}
