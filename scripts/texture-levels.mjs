// The identity of an imported image is its authored pixel chain. Its KTX2
// may also contain generated tail levels. Never infer dimensions from byte count.
import fs from "node:fs";
import path from "node:path";
import {createHash,randomUUID} from "node:crypto";
import {Worker,workerData,MessageChannel,receiveMessageOnPort} from "node:worker_threads";
import {spawn} from "node:child_process";
import {fileURLToPath} from "node:url";

// The editor exposes synchronous image readers. Keep one framed Rust stream
// on another thread so pipe backpressure never blocks its own reader.
if(workerData?.texturePort){
  const {texturePort:port,signal}=workerData;
  const exe=fileURLToPath(new URL("../.local/editor-tools/asset-index.exe",import.meta.url));
  const child=spawn(exe,["--texture-stream"],{windowsHide:true,stdio:["pipe","pipe","inherit"]});
  let failure,pending=false,header=Buffer.alloc(8),offset=0,data;
  function finish(error){
    pending=false;
    port.postMessage(error?{error}:{data},error?[]:[data.buffer]);
    Atomics.store(signal,0,1);
    Atomics.notify(signal,0);
    offset=0;data=null;
  }
  function fail(e){
    failure=e.message;
    if(pending)finish(failure);
  }
  child.on("error",fail);
  child.stdin.on("error",fail);
  child.stdout.on("error",fail);
  child.on("close",()=>fail(Error("Пересоберите asset-index.exe")));
  port.on("message",request=>{
    pending=true;
    if(failure)return finish(failure);
    child.stdin.write(request);
  });
  child.stdout.on("data",chunk=>{
    if(!pending)return;
    if(!data){
      const count=chunk.copy(header,offset);
      offset+=count;
      if(offset<8)return;
      chunk=chunk.subarray(count);
      const size=header.readUInt32LE(4);
      if(size>192*1024*1024)return fail(Error("Texture response limit"));
      data=Buffer.alloc(size);
      offset=0;
    }
    offset+=chunk.copy(data,offset);
    if(offset===data.length)finish(header.readUInt32LE()?data.toString():null);
  });
}

let session;
function stream(){
  const {port1,port2}=new MessageChannel();
  const signal=new Int32Array(new SharedArrayBuffer(4));
  const worker=new Worker(new URL(import.meta.url),{
    workerData:{texturePort:port2,signal},transferList:[port2],execArgv:[]
  });
  worker.on("error",()=>{if(session?.worker===worker)session=null;});
  worker.unref();
  port1.unref();
  return {worker,port:port1,signal};
}
function words(...values){
  const bytes=Buffer.alloc(values.length*4);
  values.forEach((n,i)=>{check(Number.isSafeInteger(n)&&n>=0);bytes.writeUInt32LE(n,4*i);});
  return bytes;
}
function request(header,parts){
  const size=header.length+parts.reduce((n,b)=>n+b.length,0);
  check(size<=160*1024*1024);
  const packet=Buffer.allocUnsafeSlow(4+size);
  packet.writeUInt32LE(size);
  let offset=4;
  for(const part of [header,...parts]){packet.set(part,offset);offset+=part.length;}
  const {worker,port,signal}=session??=stream();
  Atomics.store(signal,0,0);
  port.postMessage(packet,[packet.buffer]);
  if(Atomics.wait(signal,0,0,60000)==="timed-out"){
    worker.terminate();session=null;throw Error("Texture stream timeout");
  }
  const {error,data}=receiveMessageOnPort(port).message;
  if(error)throw Error(error);
  return Buffer.from(data.buffer,data.byteOffset,data.byteLength);
}
export function materialOp(op,...args){
  return JSON.parse(request(words(10),[Buffer.from(JSON.stringify([op,...args]))]));
}
export function animationGraph(assets,rows,order=null){
  return JSON.parse(request(words(9),[Buffer.from(JSON.stringify([assets,rows,order]))]));
}


const limit=24*1024*1024;
const sha=b=>createHash("sha256").update(b).digest("hex");
function check(ok){if(!ok)throw Error("Повреждена рабочая текстура KTX2");}
const side=x=>Number.isInteger(x)&&x>0&&x<=4096;
export const validSize=(w,h)=>side(w)&&side(h)&&w*h<=2048*2048;
export const textureDir=root=>path.join(root,"content/.registry/textures");
export function levelFile(dir,{digest,width,height,levels=1,format}){
  check(/^[a-f0-9]{64}$/.test(digest)&&validSize(width,height)&&
    Number.isInteger(levels)&&levels>=1&&levels<=1+Math.floor(Math.log2(Math.max(width,height))));
  return path.join(dir,digest+"-"+width+"x"+height+"-"+levels+(format==="G16"?"-g16":"")+".ktx2");
}

function read(file){
  const stat=fs.lstatSync(file);
  check(stat.isFile()&&stat.size<=limit);
  return fs.readFileSync(file);
}
export function legacyLevels(file,id){
  const data=read(file);
  const raw=file.endsWith(".zst")?request(words(4),[data]):data;
  check(raw.length&&sha(raw)===id);
  return raw;
}

function split(bytes,w,h,stride=4){
  const levels=[];
  for(let offset=0;offset<bytes.length;){
    const n=w*h*stride;
    check(n>0&&offset+n<=bytes.length);
    levels.push({w,h,pixels:bytes.subarray(offset,offset+n)});
    offset+=n;w=Math.max(1,w>>1);h=Math.max(1,h>>1);
  }
  return levels;
}
function pixels(levels,stride=4){
  const {w,h}=levels[0];
  return levels.map((m,i)=>{
    check(m.w===Math.max(1,w>>i)&&m.h===Math.max(1,h>>i)&&m.pixels.length===stride*m.w*m.h);
    return m.pixels;
  });
}
export function diffuseChain(levels){
  const {w,h}=levels[0];
  const chain=pixels(levels);
  if(levels.at(-1).w===1&&levels.at(-1).h===1)return chain;
  const data=request(words(1,w,h,chain.length,1,0),chain);
  return split(data,w,h).map((m,i)=>chain[i]??m.pixels);
}
export function maskChain(channels,side){
  const parts=channels.flatMap(levels=>[words(levels[0].w,levels[0].h,levels.length),...pixels(levels)]);
  return split(request(words(3,side,side,channels.length,1,0),parts),side,side).map(m=>m.pixels);
}
export function textureArray(side,chains,srgb){
  const count=Math.log2(side)+1;
  check(chains.every(c=>c.length===count&&c.every((v,i)=>v.length===4*(side>>i)**2)));
  return request(words(0,side,side,count,chains.length,srgb?16:24),chains.flat());
}
export function animationArray(frames){
  check(frames.length>=2&&frames.length<=256);
  const {w,h}=frames[0][0];
  if(frames.some(c=>c[0].w!==w||c[0].h!==h))throw Error("Размеры кадров различаются");
  const chains=frames.map(diffuseChain);
  return request(words(0,w,h,chains[0].length,frames.length,16),chains.flat());
}
export function texture2D(levels){
  return request(words(0,levels[0].w,levels[0].h,levels.length,1,0),pixels(levels));
}
export function textureSource(w,h,bytes){
  return request(words(0,w,h,1,1,1),[bytes]);
}
export function textureG16(levels){
  return request(words(0,levels[0].w,levels[0].h,levels.length,1,2),pixels(levels,2));
}
export function decodeLevels(bytes,s,firstOnly=false){
  check(bytes.length>=148&&bytes.length<=limit);
  const width=s?s.width:bytes.readUInt32LE(20),height=s?s.height:bytes.readUInt32LE(24);
  const levels=s?.levels??1,g16=s?.format==="G16";
  let data;
  try{
    data=request(words(2,width,height,levels,1,(s?0:1)|(g16?2:0)|(firstOnly?4:0)),[bytes]);
  }catch(error){throw Error("Повреждена рабочая текстура KTX2 · "+error.message,{cause:error});}
  const result=split(data,width,height,g16?2:4);
  if(s&&!firstOnly)check(sha(Buffer.concat(result.slice(0,levels).map(m=>m.pixels)))===s.digest);
  return result;
}
export function workingKtx(dir,s){
  const file=levelFile(dir,s);
  if(fs.existsSync(file)){
    const bytes=read(file);
    decodeLevels(bytes,s);
    return bytes;
  }
  check(s.format!=="G16");
  const source=path.join(dir,s.digest+".rgba");
  const raw=legacyLevels(fs.existsSync(source)?source:source+".zst",s.digest);
  return encodeLevels(s,raw);
}

function encodeLevels(s,pixels){
  check(sha(pixels)===s.digest);
  return request(words(0,s.width,s.height,s.levels??1,1,s.format==="G16"?2:0),[pixels]);
}
export function readLevels(dir,s){
  const file=levelFile(dir,s);
  const bytes=fs.existsSync(file)?read(file):workingKtx(dir,s);
  return Buffer.concat(decodeLevels(bytes,s).slice(0,s.levels??1).map(m=>m.pixels));
}
export function firstLevel(dir,s){
  if(s.format==="G16"){
    const bytes=read(levelFile(dir,s));
    if(s.sha)check(sha(bytes)===s.sha);
    const [{pixels}]=decodeLevels(bytes,s,!!s.sha);
    return request(words(5),[pixels]);
  }
  const file=levelFile(dir,s);
  if(!fs.existsSync(file))return readLevels(dir,s).subarray(0,4*s.width*s.height);
  const bytes=read(file);
  if(s.sha){check(sha(bytes)===s.sha);return decodeLevels(bytes,s,true)[0].pixels;}
  return decodeLevels(bytes,s)[0].pixels;
}

export function storeLevels(dir,s,pixels){
  const file=levelFile(dir,s);
  check(sha(pixels)===s.digest);
  if(!fs.existsSync(file)){
    fs.mkdirSync(dir,{recursive:true});
    const temp=file+"."+randomUUID()+".tmp";
    try{
      fs.writeFileSync(temp,encodeLevels(s,pixels),{flag:"wx"});
      fs.renameSync(temp,file);
    }finally{if(fs.existsSync(temp))fs.unlinkSync(temp);}
  }
  check(readLevels(dir,s).equals(pixels));
}
export function promoteLevels(stage,dir,s){
  const from=levelFile(stage,s),to=levelFile(dir,s);
  if(fs.existsSync(to)){readLevels(dir,s);return;}
  readLevels(stage,s);
  fs.mkdirSync(dir,{recursive:true});
  fs.renameSync(from,to);
}

// Material graph input packets include two dimensions before the pixels.
// Retain their existing IDs so old saved nodes continue to resolve.
export function encodeInput(packet){
  const w=packet.readUInt32LE(),h=packet.readUInt32LE(4);
  check(validSize(w,h)&&packet.length===8+w*h*4);
  return textureSource(w,h,packet.subarray(8));
}
export function readInputImage(dir,id){
  check(/^[a-f0-9]{64}$/.test(id));
  const file=path.join(dir,id+".input.ktx2");
  if(!fs.existsSync(file))return legacyLevels(path.join(dir,id+".rgba"),id);
  const [{w,h,pixels}]=decodeLevels(read(file));
  const header=Buffer.alloc(8);
  header.writeUInt32LE(w);header.writeUInt32LE(h,4);
  const packet=Buffer.concat([header,pixels]);check(sha(packet)===id);
  return packet;
}
export function storeInputImage(dir,packet){
  const id=sha(packet),file=path.join(dir,id+".input.ktx2");
  fs.mkdirSync(dir,{recursive:true});
  if(!fs.existsSync(file))fs.writeFileSync(file,encodeInput(packet),{flag:"wx"});
  check(readInputImage(dir,id).equals(packet));
  return id;
}
