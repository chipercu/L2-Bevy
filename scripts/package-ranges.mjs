// A batch request refers only to a verified, active source. Keep one block
// hot for nearby exports and verify every reread against the first pass.
import fs from "node:fs";
import {createHash} from "node:crypto";
import {spawn} from "node:child_process";
import {createInterface} from "node:readline";
import {scanPackage} from "../tools/l2-world-extractor/materials/package-tables.mjs";

const blockSize=1024*1024;
const digest=b=>createHash("sha256").update(b).digest("hex");

export function openRanges(name,file,expected){
  const fd=fs.openSync(name,"r");
  try{
    const meta=fs.fstatSync(fd);
    if(!meta.isFile()||meta.size!==expected||expected<36||expected>256*blockSize)
      throw Error("Недопустимый размер пакета "+file);
    const blocks=[],hash=createHash("sha256");
    const scratch=Buffer.allocUnsafe(blockSize);
    function readBlock(i){
      const start=i*blockSize,n=Math.min(blockSize,expected-start);
      let done=0;
      while(done<n){
        const count=fs.readSync(fd,scratch,done,n-done,start+done);
        if(!count)throw Error("Неполный блок "+file);
        done+=count;
      }
      return scratch.subarray(0,n);
    }
    let header;
    for(let i=0;i*blockSize<expected;i++){
      const block=readBlock(i);
      if(i===0)header=Buffer.from(block.subarray(0,28));
      hash.update(block);
      blocks.push(digest(block));
    }
    const prefix=header.readUInt32LE()===0x9e2a83c1?0:header.length;
    const size=expected-prefix;
    let hot=-1,part;
    return {hash:hash.digest("hex"),size,close:()=>fs.closeSync(fd),
      read(offset,length){
        if(!Number.isSafeInteger(offset)||!Number.isSafeInteger(length)||offset<0||
          length<1||length>32*blockSize||offset+length>size)throw Error("Недопустимый диапазон "+file);
        const bytes=Buffer.allocUnsafe(prefix+length);
        if(prefix)header.copy(bytes);
        for(let at=0;at<length;){
          const start=offset+at+prefix,i=Math.floor(start/blockSize);
          if(i!==hot){
            part=readBlock(i);
            if(digest(part)!==blocks[i])throw Error("Изменился пакет "+file);
            hot=i;
          }
          const n=part.copy(bytes,prefix+at,start%blockSize);
          if(!n)throw Error("Короткое чтение "+file);
          at+=n;
        }
        return prefix?scanPackage(bytes,file,{tableReader:raw=>raw}):bytes;
      }
    };
  }catch(e){fs.closeSync(fd);throw e;}
}

export async function supply(stream,source,range){
  if(!source||!Array.isArray(range)||range.length!==2)throw Error("Ошибка запроса пакета");
  const bytes=source.read(...range);
  await new Promise((resolve,reject)=>stream.write(bytes,e=>e?reject(e):resolve()));
}

export function streamAttributes(exe,stem,source,rows){
  return exchange(exe,["--attribute-stream",stem,String(source.size),rows.map(a=>a.ref+":"+(a.working?.vertices??0)).join(",")],[source]);
}

export function streamAnimations(exe,stem,source){
  return exchange(exe,["--animations-stream",stem,String(source.size)],[source]);
}

export async function streamInventory(exe,stem,source){
  return exchange(exe,["--plan-stream",stem,String(source.size),source.hash],[source]);
}

export async function streamGraph(exe,files){
  if(!files.length||files.length>128)throw Error("Размер группы пакетов вне лимита");
  const plan=Buffer.from(files.map(({file,source,roots})=>
    [source.size,file,source.hash,roots].join("\t")).join("\n"));
  if(plan.length>4*1024*1024)throw Error("Слишком много секций в графе");
  const header=Buffer.alloc(4);
  header.writeUInt32LE(plan.length);
  return exchange(exe,["--stream-graph"],files.map(f=>f.source),Buffer.concat([header,plan]));
}

async function exchange(exe,args,sources,manifest){
  const child=spawn(exe,args,{windowsHide:true,timeout:120000});
  const done=new Promise(resolve=>{
    child.once("error",resolve);
    child.once("close",resolve);
  });
  child.stdin.on("error",()=>{});
  let error="",report,source=manifest?null:sources[0];
  child.stderr.setEncoding("utf8").on("data",s=>error=(error+s).slice(-512));
  if(manifest)child.stdin.write(manifest);
  try{
    for await(const line of createInterface({input:child.stdout,crlfDelay:Infinity})){
      const value=JSON.parse(line);
      if(manifest&&Number.isInteger(value.source)&&sources[value.source])source=sources[value.source];
      else if(value.range)await supply(child.stdin,source,value.range);
      else if(!report&&Array.isArray(manifest?value.assets:value.objects))report=value;
      else throw Error("Неверный отчёт импорта");
    }
    const exit=await done;
    if(exit instanceof Error)throw exit;
    if(exit!==0||!report)throw Error("Чтение таблиц прервано · "+error.trim());
    return report;
  }finally{
    child.stdin.end();
    if(child.exitCode===null)child.kill();
    await done;
  }
}
