// The identity of an imported image is its authored pixel chain. Its KTX2
// may also contain generated tail levels. Never infer dimensions from byte count.
import fs from "node:fs";
import path from "node:path";
import {createHash,randomUUID} from "node:crypto";
import {zstdDecompressSync} from "node:zlib";
import {texture2D,textureSource,textureG16} from "./terrain-mips.mjs";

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
  const raw=file.endsWith(".zst")?zstdDecompressSync(data,{maxOutputLength:limit}):data;
  check(raw.length&&sha(raw)===id);
  return raw;
}

// Strict reader for our own single-face RGBA8 and R16 + Zstd profiles.
export function decodeLevels(bytes,s,firstOnly=false){
  check(bytes.length>=148&&bytes.length<=limit&&bytes.subarray(0,12).toString("hex")==="ab4b5458203230bb0d0a1a0a");
  const u=i=>bytes.readUInt32LE(i),size=i=>Number(bytes.readBigUInt64LE(i));
  const width=u(20),height=u(24),count=u(40),levels=s?.levels??1,dfd=80+24*count;
  const g16=s?.format==="G16",stride=g16?2:4,descriptor=g16?44:92;
  check(validSize(width,height)&&count>=1&&count<=13&&Number.isInteger(levels)&&levels>=1&&levels<=count&&
    (g16?u(12)===70:u(12)===43||u(12)===37)&&u(16)===(g16?2:1)&&!u(28)&&!u(32)&&u(36)===1&&u(44)===2&&
    u(48)===dfd&&u(52)===descriptor&&dfd+descriptor<=bytes.length&&bytes.subarray(56,80).every(x=>!x));
  if(s)check(s.width===width&&s.height===height&&[width,height].every(n=>Number.isInteger(Math.log2(n)))&&
    (g16?count===levels&&count<=1+Math.log2(Math.max(width,height)):u(12)===43&&count===1+Math.log2(Math.max(width,height))));
  else check(count===1);
  check(u(dfd)===descriptor&&u(dfd+8)===((descriptor-4)*65536+2)&&bytes[dfd+12]===1&&bytes[dfd+14]===(u(12)===43?2:1)&&bytes[dfd+20]===stride);
  if(g16)check(!u(dfd+4)&&u(dfd+12)===0x010101&&!u(dfd+16)&&u(dfd+20)===2&&
    !u(dfd+24)&&u(dfd+28)===0x000f0000&&!u(dfd+32)&&!u(dfd+36)&&u(dfd+40)===65535);
  let offset=dfd+descriptor;
  const result=[];
  for(let i=count-1;i>=0;i--){
    const at=80+24*i,start=size(at),n=size(at+8);
    const w=Math.max(1,width>>i),h=Math.max(1,height>>i),raw=stride*w*h;
    check(start===offset&&n>0&&start+n<=bytes.length&&size(at+16)===raw);
    offset+=n;
    if(firstOnly&&i)continue;
    const pixels=zstdDecompressSync(bytes.subarray(start,offset),{maxOutputLength:raw});
    check(pixels.length===raw);
    result[i]={w,h,pixels};
  }
  check(offset===bytes.length);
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
  let offset=0;
  const levels=Array.from({length:s.levels??1},(_,i)=>{
    const w=Math.max(1,s.width>>i),h=Math.max(1,s.height>>i);
    const start=offset;offset+=(s.format==="G16"?2:4)*w*h;
    return {w,h,pixels:pixels.subarray(start,offset)};
  });
  check(offset===pixels.length);
  return s.format==="G16"?textureG16(levels):texture2D(levels);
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
    const rgba=Buffer.alloc(s.width*s.height*4,255);
    for(let i=0;i<pixels.length;i+=2)rgba.fill(pixels[i+1],2*i,2*i+3);
    return rgba;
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
