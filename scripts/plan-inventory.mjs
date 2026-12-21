// Offline editor task. Only the active source and paths from the Rust index
// are accepted. Persist table metadata, never package bytes or pixel data.
import fs from "node:fs";
import path from "node:path";
import {createHash,randomUUID} from "node:crypto";
import {openRanges,streamInventory} from "./package-ranges.mjs";
import {spawnSync} from "node:child_process";
import {clientFile,clientRoot} from "./client-sources.mjs";
import {packageName,scanPackage} from "../tools/l2-world-extractor/materials/package-tables.mjs";

const MiB=1024*1024;
const sha=data=>createHash("sha256").update(data).digest("hex");

export function planFolder(project){
  let dir=project;
  for(const part of ["target","editor-cache","import-plan"]){
    dir=path.join(dir,part);
    if(!fs.existsSync(dir))fs.mkdirSync(dir);
    if(!fs.lstatSync(dir).isDirectory())throw Error("Проверьте папку кэша плана");
  }
  return dir;
}
export function save(file,doc){
  const temp=file+"."+randomUUID()+".tmp";
  fs.writeFileSync(temp,JSON.stringify(doc),{flag:"wx"});
  try{fs.renameSync(temp,file);}finally{if(fs.existsSync(temp))fs.unlinkSync(temp);}
}

function native(project,args,input){
  const r=spawnSync(path.resolve(project,".local/editor-tools/asset-index.exe"),args,
    {cwd:project,input,encoding:"utf8",maxBuffer:34*MiB,windowsHide:true,timeout:60000});
  if(r.error)throw r.error;
  if(r.status!==0)throw Error(args.length?"Ошибка таблиц пакета":"Каталог клиента недоступен");
  return r.stdout;
}

export async function metadata(folder,stem,hash,read){
  const key=sha(JSON.stringify([3,stem,hash]));
  const cache=path.join(folder,key+".json");
  if(fs.lstatSync(cache,{throwIfNoEntry:false})?.isFile()){
    try{
      const doc=JSON.parse(fs.readFileSync(cache,"utf8"));
      if(doc.key===key&&doc.check===sha(JSON.stringify(doc.data)))return {...doc.data,cached:true};
    }catch{/* A corrupt cache entry is rebuilt below. */}
  }
  const data=await read();
  save(cache,{key,check:sha(JSON.stringify(data)),data});
  return {...data,cached:false};
}

export async function inventory(project,root,progress){
  const folder=planFolder(project);
  const entries=native(project,[]).split(/\r?\n/).filter(l=>/\.(usx|utx)$/i.test(l));
  if(!entries.length)throw Error("В источнике нет USX или UTX");
  const result=[];
  for(const [i,line] of entries.entries()){
    const [,size,file]=line.split("\t");
    const record={file,bytes:Number(size)};
    if(i%10===0||i+1===entries.length)progress(i+1,entries.length,file);
    try{
      const name=clientFile(file,root);
      const stat=name&&fs.lstatSync(name);
      if(!stat?.isFile()||stat.size!==record.bytes)throw Error("Файл изменился");
      if(stat.size>256*MiB)throw Error("Пакет больше 256 МиБ");
      const stem=packageName(file);
      if(stat.size>64*MiB){
        const source=openRanges(name,file,stat.size);
        try{
          record.hash=source.hash;
          Object.assign(record,await metadata(folder,stem,record.hash,()=>
            streamInventory(path.resolve(project,".local/editor-tools/asset-index.exe"),stem,source)));
        }finally{source.close();}
      }else{
        const bytes=fs.readFileSync(name);
        if(bytes.length!==stat.size)throw Error("Файл изменился");
        record.hash=sha(bytes);
        Object.assign(record,await metadata(folder,stem,record.hash,()=>scanPackage(bytes,file,{
          tableReader:raw=>JSON.parse(native(project,["--plan-package",stem,record.hash],raw))
        })));
      }
    }catch(e){
      if(["ENOSPC","EACCES","EPERM","EIO","ENOMEM","ENOBUFS"].includes(e.code)||e.syscall?.startsWith("spawn"))throw e;
      record.error=e.code||"Не удалось прочитать пакет";
    }
    result.push(record);
  }
  if(clientRoot(project)!==root)throw Error("Источник изменился. Повторите расчёт");
  if(!result.some(p=>p.objects))throw Error("Нет прочитанных пакетов. Проверьте источник и сборку Rust");
  return result;
}
