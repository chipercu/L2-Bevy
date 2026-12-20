// A SequenceItems array contains tagged structs, with package-local name indices.
import fs from "node:fs";
import {clientFile} from "./client-sources.mjs";
import {scanPackage} from "../tools/l2-world-extractor/materials/package-tables.mjs";
import {cursor,readMaterialProperties} from "../tools/l2-world-extractor/materials/properties.mjs";

export function readSequence(bytes,names,resolve){
  const c=cursor(bytes,0,bytes.length),count=c.compact();
  if(count<2||count>4)return;
  const steps=[];
  for(let i=0;i<count;i++){
    const {tags,tagBytes}=readMaterialProperties(bytes,names,{offset:c.pos(),size:c.left()});
    c.take(tagBytes);
    if(tags.length!==3||new Set(tags.map(t=>t.name)).size!==3)return;
    const field=name=>tags.find(t=>t.name===name)?.decoded;
    const targetId=resolve(field("Material")?.ref);
    const seconds=field("Time")?.value,action=field("Action")?.value;
    if(!targetId||!Number.isFinite(seconds)||seconds<0||seconds>360||![0,1].includes(action))return;
    steps.push({targetId,seconds,action});
  }
  if(!c.left())return steps;
}

export function sequenceAttributes(assets,client){
  const result={};
  const roots=assets.filter(a=>a.classPath==="Engine.MaterialSequence");
  const byRef=new Map(assets.filter(a=>a.kind==="texture"||a.kind==="material").map(a=>[a.packageHash+":"+a.ref,a.id]));
  for(const [file,list] of Object.entries(Object.groupBy(roots,a=>a.file))){
    let names;
    const pkg=scanPackage(fs.readFileSync(clientFile(file,client)),file.split("/").at(-1),
      {textureMetadata:false,onPackage:p=>names=p.names});
    for(const a of list){
      if(pkg.sha256!==a.packageHash)throw Error("Изменился пакет "+file);
      const hex=a.ir.tags.find(t=>t.name==="SequenceItems")?.hex;
      if(!hex)continue;
      const steps=readSequence(Buffer.from(hex,"hex"),names,ref=>byRef.get(a.packageHash+":"+ref));
      if(steps)result[a.id]=steps;
    }
  }
  return result;
}
