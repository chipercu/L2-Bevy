// Content addresses always identify raw RGBA levels. Storage can change
// independently of project revisions, material bindings and KTX2 output.
import fs from "node:fs";
import path from "node:path";
import {createHash,randomUUID} from "node:crypto";
import {zstdCompressSync,zstdDecompressSync} from "node:zlib";

const limit=24*1024*1024;
function check(bytes,id){
  if(!bytes.length||bytes.length>limit||createHash("sha256").update(bytes).digest("hex")!==id)
    throw Error("Повреждены уровни текстуры "+id);
}
function base(dir,id){
  if(!/^[a-f0-9]{64}$/.test(id))throw Error("Неверный идентификатор текстуры");
  return path.join(dir,id+".rgba");
}
export const textureDir=root=>path.join(root,"content/.registry/textures");

export function readLevels(dir,id){
  const file=base(dir,id),raw=fs.existsSync(file);
  const name=raw?file:file+".zst";
  const stat=fs.lstatSync(name);
  if(!stat.isFile()||stat.size>limit)throw Error("Недопустимый размер текстуры "+id);
  const bytes=fs.readFileSync(name);
  const result=raw?bytes:zstdDecompressSync(bytes,{maxOutputLength:limit});
  check(result,id);
  return result;
}

export function storeLevels(dir,id,bytes){
  const file=base(dir,id);
  check(bytes,id);
  if(!fs.existsSync(file)&&!fs.existsSync(file+".zst")){
    fs.mkdirSync(dir,{recursive:true});
    const compressed=zstdCompressSync(bytes);
    const smaller=compressed.length<bytes.length;
    const temp=file+"."+randomUUID()+".tmp";
    try{
      fs.writeFileSync(temp,smaller?compressed:bytes,{flag:"wx"});
      fs.renameSync(temp,smaller?file+".zst":file);
    }finally{if(fs.existsSync(temp))fs.unlinkSync(temp);}
  }
  readLevels(dir,id);
}

// Stage and content are on the same project volume. Keep one copy only.
export function promoteLevels(stage,dir,id){
  const from=base(stage,id),to=base(dir,id);
  if(fs.existsSync(to)||fs.existsSync(to+".zst")){readLevels(dir,id);return;}
  const suffix=fs.existsSync(from)?"":".zst";
  readLevels(stage,id);
  fs.mkdirSync(dir,{recursive:true});
  fs.renameSync(from+suffix,to+suffix);
}
