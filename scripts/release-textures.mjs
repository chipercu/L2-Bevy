// Offline only. Keep the lossless fallback and build native GPU blocks from
// the same authored levels. The browser never receives intermediate UASTC.
import {zstdDecompressSync} from "node:zlib";
import fs from "node:fs";
import path from "node:path";
import {spawnSync} from "node:child_process";
import {createHash,randomUUID} from "node:crypto";

const hash=b=>createHash("sha256").update(b).digest("hex");
const formats={bc1:[131,132],bc5:[141,141],bc7:[145,146],astc:[157,158],"etc-rgba":[151,152]};
const profiles={bc1:"desktop/bc",bc7:"desktop/bc",bc5:"desktop/bc5",astc:"mobile/astc","etc-rgba":"mobile/etc2"};

export function findEncoder(project){
  const exe=process.env.L2_KTX_CLI||path.join(project,".local/editor-tools/ktx-4.4.2/bin/ktx.exe");
  if(!path.isAbsolute(exe))throw Error("L2_KTX_CLI должен быть абсолютным путём");
  const r=spawnSync(exe,["--version"],{windowsHide:true,encoding:"utf8"});
  if(r.error?.code==="ENOENT"&&!process.env.L2_KTX_CLI)return;
  if(r.status!==0||!/ktx version: v?4\.4\.2\b/.test(r.stdout+r.stderr))throw Error("Требуется ktx 4.4.2");
  return exe;
}
function run(exe,args,bytes){
  const p=spawnSync(exe,[...args,"-","-"],{input:bytes,windowsHide:true,timeout:180000,maxBuffer:40*1024*1024});
  if(p.error)throw p.error;
  if(p.status!==0)throw Error("KTX · "+p.stderr.toString().slice(-600));
  return p.stdout;
}
function valid(data,source,target){
  if(data.length<104||!data.subarray(0,12).equals(source.subarray(0,12)))return false;
  const u=n=>data.readUInt32LE(n);
  if(u(12)!==formats[target][Number(source.readUInt32LE(12)===43)]||u(44)!==0||
     !data.subarray(20,44).equals(source.subarray(20,44))||data.length<80+24*u(40))return false;
  let end=data.length;
  for(let i=0;i<u(40);i++){
    const off=80+i*24,start=Number(data.readBigUInt64LE(off));
    const n=Math.max(u(32),1)*Math.ceil(Math.max(1,u(20)>>i)/4)*Math.ceil(Math.max(1,u(24)>>i)/4)*(target==="bc1"?8:16);
    if(start<80+24*u(40)||start+n>end||data.readBigUInt64LE(off+8)!==BigInt(n)||data.readBigUInt64LE(off+16)!==BigInt(n))return false;
    end=start;
  }
  return true;
}
function cached(file,source,target){
  try{
    const bytes=fs.readFileSync(file);
    if(hash(bytes)===fs.readFileSync(file+".sha","utf8")&&valid(bytes,source,target))return bytes;
  }catch(e){if(e.code!=="ENOENT")throw e;}
}
function put(file,bytes){
  const temp=file+"-"+randomUUID();
  fs.writeFileSync(temp,bytes,{flag:"wx"});
  fs.renameSync(temp,file);
}
function opaque(source){
  if(source.readUInt32LE(44)!==2)return false;
  for(let i=0;i<source.readUInt32LE(40);i++){
    const p=80+24*i,at=Number(source.readBigUInt64LE(p)),n=Number(source.readBigUInt64LE(p+8));
    const pixels=zstdDecompressSync(source.subarray(at,at+n),{maxOutputLength:64*1024*1024});
    for(let j=3;j<pixels.length;j+=4)if(pixels[j]!==255)return false;
  }
  return true;
}

export function* gpuVariants(project,exe,name,source,usage="color"){
  if(!exe||!name.endsWith(".ktx2"))return;
  const field=n=>source.readUInt32LE(n);
  if(source.length<104||source.subarray(0,12).toString("hex")!=="ab4b5458203230bb0d0a1a0a"||
     ![37,43].includes(field(12))||field(36)!==1||field(28)||!field(40)||field(40)>13)
    throw Error("Неподдерживаемый KTX2 "+name);
  // WebGPU requires block-aligned base dimensions on baseline devices.
  if(field(20)%4||field(24)%4)return;
  const folder=path.join(project,"target/editor-cache/gpu-ktx-4.4.2-v1");
  fs.mkdirSync(folder,{recursive:true});
  const id=hash(source);
  const desktop=usage==="normal"?"bc5":usage==="color"&&opaque(source)?"bc1":"bc7";
  let intermediate;
  for(const target of [desktop,"astc","etc-rgba"]){
    const file=path.join(folder,id+"-"+target+".ktx2");
    let bytes=cached(file,source,target);
    if(!bytes){
      intermediate??=run(exe,["encode","--codec","uastc","--uastc-quality","1"],source);
      bytes=run(exe,["transcode","--target",target],intermediate);
      if(!valid(bytes,source,target))throw Error("Ошибочный профиль "+target+" · "+name);
      put(file,bytes);put(file+".sha",hash(bytes));
    }
    yield [profiles[target]+"/"+name,bytes];
  }
}
