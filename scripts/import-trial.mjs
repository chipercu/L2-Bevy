import {exportTemp} from "./export-temp.mjs";
// Compile one USX at a time with its planned dependencies. Never publish to
// the editor project. The only persistent output is a numeric/diagnostic report.
import fs from "node:fs";
import path from "node:path";
import {pathToFileURL} from "node:url";
import {createHash} from "node:crypto";
import {clientRoot} from "./client-sources.mjs";
import {spawnSync} from "node:child_process";

// The scratch workspace is owned by this trial. Keep the editor source check
// in the same native entry point as the regional import.
export function compilePackage(root,workspace,client,group){
  if(clientRoot(root)!==client)throw Error("Источник изменился");
  const settings=path.join(workspace,".local/editor-settings.ini");
  fs.mkdirSync(path.dirname(settings),{recursive:true});
  fs.writeFileSync(settings,"[sources]\nroot="+client+"\n",{flag:"wx"});
  try{
    const files=group.map(({file,hash,bytes,mesh})=>({file,hash,bytes,mesh}));
    const result=spawnSync(path.resolve(root,".local/editor-tools/asset-index.exe"),["--trial-usx"],{
      cwd:workspace,env:{...process.env,L2_EDITOR_IMPORT_ROOT:client},windowsHide:true,
      input:JSON.stringify(files),encoding:"utf8",maxBuffer:8*1024*1024,timeout:180000
    });
    if(result.error)throw result.error;
    if(result.status!==0)throw Error(result.stderr.trim()||"Ошибка пробного импорта USX");
    return JSON.parse(result.stdout);
  }finally{fs.unlinkSync(settings);}
}
import {importBatch} from "./asset-batch.mjs";
import {planImport} from "./plan-import.mjs";

const MiB=1024*1024;
const hash=b=>createHash("sha256").update(b).digest("hex");
const mib=n=>(n/MiB).toFixed(1).replace(".",",")+" МиБ";
const sum=(rows,fn)=>rows.reduce((n,p)=>n+fn(p),0);
const usx=p=>/\.usx$/i.test(p.file)&&p.mesh>0;
const ordered=(a,b)=>a.bytes-b.bytes||a.file.localeCompare(b.file,"en");
const unique=rows=>[...new Set(rows)];

export function groups(packages,selection=[]){
  const index=new Map(packages.map(p=>[p.file,p]));
  if(index.size!==packages.length)throw Error("Повтор пакета в плане");
  const candidates=packages.filter(usx).sort(ordered);
  const closure=root=>{
    const set=new Set([root]);
    for(const p of set){
      if(!p||p.error||!/^(StaticMeshes|SysTextures|Textures)\/[^/\\:\x00-\x1f]+\.(usx|utx)$/i.test(p.file)||
         !/^[a-f0-9]{64}$/.test(p.hash)||!Number.isSafeInteger(p.bytes)||p.bytes<36||p.bytes>256*MiB)
        throw Error("Проверьте состав и целостность плана");
      for(const file of p.dependencies)set.add(index.get(file));
    }
    return [...set];
  };
  if(!Array.isArray(selection)||selection.length>16||unique(selection).length!==selection.length)
    throw Error("Выберите до 16 разных пакетов");
  if(selection.length)return selection.map(key=>{
    const matches=candidates.filter(r=>r.hash===key);
    if(matches.length!==1)throw Error("Выбранный пакет отсутствует или неоднозначен");
    return closure(matches[0]);
  });
  if(!candidates.length)throw Error("В плане нет моделей USX");
  // Sample four size strata. Include high fan-out and the largest graph
  // deliberately, so the result is not a projection of the complete library.
  const sample=[];
  for(let i=0;i<4;i++){
    const part=candidates.slice(Math.floor(i*candidates.length/4),Math.floor((i+1)*candidates.length/4));
    if(!part.length)continue;
    sample.push(part[Math.floor(part.length/2)],part.at(-1),
      part.reduce((a,b)=>a.dependencies.length>=b.dependencies.length?a:b));
  }
  const heavy=candidates.map(p=>[p,sum(closure(p),d=>d.bytes)]).sort((a,b)=>b[1]-a[1]);
  sample.push(heavy[0][0],candidates.find(p=>p.qualified),candidates.find(p=>p.review),candidates.find(p=>!p.dependencies.length));
  return unique(sample.filter(Boolean)).map(closure);
}

function available(dir){
  const {bsize,bavail}=fs.statfsSync(dir);
  return bsize*bavail;
}

export function measure(dir){
  const files=[];
  function visit(base){
    for(const ent of fs.readdirSync(path.join(dir,base),{withFileTypes:true})){
      const name=base+ent.name;
      if(ent.isDirectory())visit(name+"/");
      else if(ent.isFile())files.push([name,fs.statSync(path.join(dir,name)).size]);
      else throw Error("Неожиданный файл в пробной сборке");
    }
  }
  visit("");
  return files;
}

export function footprint(files){
  const out={glb:0,mesh:0,levels:0,ktx:0,other:0,total:0};
  for(const [file,n] of files){
    const key=file.endsWith(".glb")?"glb":file.endsWith(".l2m")?"mesh":
      file.endsWith(".ktx2")?(file.startsWith("content/")?"levels":"ktx"):/\.rgba(\.zst)?$/.test(file)?"levels":"other";
    out[key]+=n;
    out.total+=n;
  }
  return out;
}

function reserve(dir){
  if(available(dir)<512*MiB)throw Error("Осталось менее 512 МиБ. Пробная сборка остановлена.");
}

export async function trial(root,client,selection=[],progress=console.log,plan){
  if(!client||client!==clientRoot(root))throw Error("Проверьте активный источник");
  if(!plan)throw Error("Сначала рассчитайте план импорта");
  const batches=groups(plan.packages,selection);
  const registry=path.join(root,"content/.registry/registry.json");
  const revision=()=>fs.existsSync(registry)?hash(fs.readFileSync(registry)):null;
  const before=revision();
  const current=before?JSON.parse(fs.readFileSync(registry,"utf8")).current:null;
  if(current!==plan.revision)throw Error("Библиотека изменилась. Повторите расчёт.");
  const rows=[],outputs=new Map();
  let peak=0,staging=0;
  const started=Date.now();
  for(const [i,group] of batches.entries()){
    const p=group[0];
    progress((i+1)+" / "+batches.length+" · "+p.file+" · "+"моделей "+p.mesh);
    reserve(root);
    if(clientRoot(root)!==client||revision()!==before)throw Error("Источник или проект изменился");
    const job=exportTemp(root,"trial"),workspace=job.dir;
    const row={file:p.file,hash:p.hash,source:sum(group,r=>r.bytes),packages:group.length,
      selected:p.mesh,models:0,ready:0,peak:0,stage:0};
    rows.push(row);
    const checkpoint=()=>{
      const entries=measure(workspace);
      row.peak=Math.max(row.peak,sum(entries,r=>r[1]));
      row.stage=Math.max(row.stage,sum(entries,([file,n])=>file.includes("/stage-")?n:0));
      peak=Math.max(peak,row.peak);
      staging=Math.max(staging,row.stage);
      reserve(root);
    };
    try{
      const built=await compilePackage(root,workspace,client,group);
      row.errors=built.errors;
      row.warnings=built.warnings;
      row.issues=built.issues??0;
      row.models=built.models;
      checkpoint();
      if(!row.models)continue;
      const result=await importBatch(root,workspace,client,built.revision,()=>{},{
        checkpoint,checkDisk:()=>reserve(root)
      });
      row.rejected=result.rejected;
      row.ready=result.added+result.ready;
      checkpoint();
      const files=measure(workspace).filter(([file])=>file.startsWith("assets/")||file.startsWith("content/"));
      row.bytes=footprint(files);
      for(const [file,n] of files){
        // Registry history is package-specific, while payloads are content-addressed.
        const key=/^(content\/\.registry|assets)\/(meshes|textures|materials)\//.test(file)?file:i+"/"+file;
        if(outputs.has(key)&&outputs.get(key)!==n)throw Error("Размер ресурса изменился");
        outputs.set(key,n);
      }
    }catch(e){
      if(["ENOSPC","EIO","EPERM","EACCES"].includes(e.code))throw e;
      reserve(root);
      row.error=e.message;
      progress("Пропуск · "+e.message);
    }finally{
      job.close();
    }
  }
  if(before!==revision()||clientRoot(root)!==client)throw Error("Проект изменился во время проверки");
  const bytes=footprint(outputs);
  const totals={selected:sum(rows,r=>r.selected),models:sum(rows,r=>r.models),ready:sum(rows,r=>r.ready),
    failed:rows.filter(r=>r.error).length,bytes,peak,staging,elapsedMs:Date.now()-started};
  progress([
    "Пробная сборка · пакетов "+rows.length+" · ошибок "+totals.failed,
    "Геометрия "+totals.models+" из "+totals.selected+" · с материалами "+totals.ready+" · без полного комплекта "+(totals.models-totals.ready),
    "Рабочие GLB "+mib(bytes.glb)+" · рабочие KTX2 "+mib(bytes.levels),
    "Игровые модели "+mib(bytes.mesh)+" · карты KTX2 "+mib(bytes.ktx),
    "Прочие файлы "+mib(bytes.other)+" · суммарно без повторов "+mib(bytes.total),
    "Наибольший объём одного пакета при замерах "+mib(peak)+" · промежуточные текстуры до "+mib(staging),
    "Библиотека сохранена без изменений."
  ].join("\n"));
  return {totals,rows};
}

if(process.argv[1]&&pathToFileURL(process.argv[1]).href===import.meta.url){
  try{
    const stream=process.env.L2_EDITOR_REPORT==="stdio";
    if(stream)console.log=console.error;
    const plan=stream?JSON.parse(fs.readFileSync(0,"utf8")):await planImport();
    const report=await trial(process.cwd(),process.env.L2_EDITOR_IMPORT_ROOT,process.argv.slice(2),console.log,plan);
    if(stream)process.stdout.write(JSON.stringify(report));
    const {totals}=report;
    if(totals.failed||totals.selected!==totals.ready)process.exitCode=2;
  }catch(e){console.error(e.message);process.exitCode=1;}
}
