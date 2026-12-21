// Local bridge to the Rust batch worker. It requests one verified source at a
// time and sends one surface at a time. No package or pixel list is accumulated.
import {shaderSurface,surfaceInput,unassigned,directMode} from "./mesh-surfaces.mjs";
import {spawn} from "node:child_process";
import {createHash} from "node:crypto";
import fs from "node:fs";
import path from "node:path";
import {clientFile} from "./client-sources.mjs";
import {openRanges,supply} from "./package-ranges.mjs";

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

function row(a,cached,byId){
  check(!/[\r\n\t]/.test(a.path));
  const base=[a.id,a.path,a.packageHash,a.ref,cached];
  if(a.classPath==="Engine.Texture")return ["T",...base,directMode(a)];
  if(["Engine.Shader","Engine.FinalBlend"].includes(a.classPath)){
    const input=surfaceInput(a,byId);
    if(input)return ["S",...base,input.texture,input.ref];
  }
  return ["X",...base];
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

export async function runBatch(root,client,byId,models,cache,stage,progress,images=[]){
  const packages=new Map(),rows=[],results=new Map(),rejected=[],accepted=[];
  const pending=new Set(models.keys());
  const entries=new Set(images);
  check(!images.length||models.size===0);
  const sources=new Map();
  if(images.length)for(const a of byId.values()){
    if(!a.file?.toLowerCase().endsWith(".utx"))continue;
    const stem=path.posix.basename(a.file).slice(0,-4).toLowerCase();
    if(!sources.has(stem))sources.set(stem,a);
    else if(sources.get(stem)?.file!==a.file)sources.set(stem,null);
  }
  for(const [id,slots] of models){
    const mesh=byId.get(id);
    const keys=slots.filter(i=>!unassigned(mesh.links[i])).map(i=>mesh.links[i]?.targetId??"0000000000000000");
    for(const key of keys)entries.add(key);
    rows.push(["M",id,keys.join(",")||"0000000000000000"]);
  }
  for(const key of entries){
    const a=byId.get(key);
    if(!a)continue;
    const record=row(a,cache.get(key)??0,byId);
    if(images.length){
      check(record[0]==="T");
      record[0]="I";record.pop();
    }
    rows.push(record);
    if(record[0]==="S")entries.add(record[6]);
    if(record[0]!=="X")packages.set(a.packageHash,a);
  }
  const plan=Buffer.from(rows.map(r=>r.join("\t")).join("\n"));
  check(plan.length>0&&plan.length<=16*MiB,"Превышен размер списка моделей");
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
  const packages=new Map();
  for(const id of models){
    for(const l of byId.get(id).links){
      const a=byId.get(l.targetId);
      if(!a)continue;
      packages.set(a.file,a);
      const layer=a.kind==="material"&&surfaceInput(a,byId);
      if(layer){const base=byId.get(layer.texture);packages.set(base.file,base);}
      for(const key of a.dependencies){
        const dep=byId.get(key);
        if(dep.kind==="texture")packages.set(dep.file,dep);
      }
    }
  }
  for(const a of packages.values())if(!requested.has(a.packageHash))openSource(client,a).close();
}
