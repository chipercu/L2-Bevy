import {clientRoot,clientFile} from "../../scripts/client-sources.mjs";
// Read-only inventory for the two Salvation reference maps. No mesh payload,
// class defaults, actor pivot or rotation convention is inferred here.
import fs from "node:fs";
import path from "node:path";
import {fileURLToPath,pathToFileURL} from "node:url";
import {scanPackage,key,packageName} from "./materials/package-tables.mjs";
import {cursor,readMaterialProperties} from "./materials/properties.mjs";
import {createResolver} from "./materials/resolver.mjs";
import {readLevelActors} from "./legacy/bsp-level.mjs";

const actorClass="Engine.StaticMeshActor";
const meshClass="Engine.StaticMesh";
const meta=({file,version,license,sha256,bytes})=>({file,version,license,sha256,bytes});
const read=file=>{
  if(fs.statSync(file).size>256*1024*1024)throw Error("Package size limit");
  return fs.readFileSync(file);
};

export function actorTags(data,names,exp){
  const c=cursor(data,exp.offset,exp.offset+exp.size);
  // Validate the observed state frame against this actor's actual class ref.
  if(c.compact()!==exp.classRef||c.compact()!==exp.classRef)throw Error("Unexpected actor frame class");
  c.take(12);
  if(c.compact()!==-1)throw Error("Unexpected actor frame suffix");
  const props=readMaterialProperties(data,names,{offset:c.pos(),size:c.left()});
  if(props.nativeBytes)throw Error("Unexpected actor tail");
  const get=(name,kind)=>{
    const matches=props.tags.filter(t=>t.name===name);
    if(!matches.length)return null;
    const [t]=matches;
    if(matches.length!==1||t.index!==null||t.decoded.kind!==kind||
       (name==="DrawScale"&&t.type!==4))throw Error("Invalid actor tag "+name);
    return kind==="object"?t.decoded.ref:t.decoded.value;
  };
  const location=get("Location","vector");
  if(!location)throw Error("Missing Location");
  return {
    location,rotation:get("Rotation","rotator"),prePivot:get("PrePivot","vector"),
    drawScale:get("DrawScale","number"),drawScale3D:get("DrawScale3D","vector"),
    meshRef:get("StaticMesh","object"),instanceRef:get("StaticMeshInstance","object"),
    levelInfoRef:get("Level","object"),tags:props.tags,frameHex:data.subarray(exp.offset,c.pos()).toString("hex")
  };
}

export function scanMap(source,file){
  let decoded;
  const p=scanPackage(source,file,{textureMetadata:false,onPackage:value=>decoded=value});
  const levels=p.exports.filter(e=>e.classPath==="Engine.Level");
  if(levels.length!==1)throw Error("Expected one Level");
  const level=readLevelActors({
    version:p.version,license:p.license,data:decoded.data,names:decoded.names,
    exports:p.exports.map(e=>({...e,dataOffset:e.offset})),
    objectName:r=>(r>0?p.exports[r-1]:p.imports[-r-1])?.path??""
  },levels[0].ref);
  const order=new Map();
  level.actorRefs.forEach((ref,i)=>{
    if(order.has(ref))throw Error("Repeated Level actor "+ref);
    order.set(ref,i);
  });
  const actors=p.exports.filter(e=>e.classPath===actorClass).map(e=>{
    const actor={ref:e.ref,name:e.name,path:e.path,levelIndex:order.get(e.ref)??null,
      offset:e.offset,size:e.size,flags:e.flags};
    try{
      const props=actorTags(decoded.data,decoded.names,e);
      if(p.exports[props.levelInfoRef-1]?.classPath!=="Engine.LevelInfo")
        throw Error("Invalid LevelInfo reference");
      return {...actor,...props};
    }catch(err){
      return {...actor,error:err.message,rawHex:decoded.data.subarray(e.offset,e.offset+e.size).toString("hex")};
    }
  });
  actors.sort((a,b)=>(a.levelIndex??Infinity)-(b.levelIndex??Infinity)||a.ref-b.ref);
  return {p,levelRef:level.levelRef,actors};
}

function link(p,ref,expected,resolve){
  if(ref===null)return {status:"absent"};
  const result=resolve(p.file,ref);
  const imp=ref<0?p.imports[-ref-1]:null;
  const name=imp?.path??result.target?.path??null;
  if((imp&&key(imp.classPackage+"."+imp.className)!==key(expected))||
     (result.target&&key(result.target.classPath??"")!==key(expected)))
    return {status:"class-mismatch",ref,path:name};
  return {...result,path:name};
}

export function inventory(maps,packages){
  const resolve=createResolver([...maps.map(m=>m.p),...packages]);
  const regions=maps.map(({p,actors,levelRef})=>{
    const models=new Map();
    const rows=actors.map(a=>{
      const id=p.sha256+":"+a.ref;
      if(a.error)return {...a,id,status:"invalid-actor"};
      const mesh=link(p,a.meshRef,meshClass,resolve);
      const instance=link(p,a.instanceRef,"Engine.StaticMeshInstance",resolve);
      // One source link per signed reference. Repeated actors share this record.
      if(!models.has(a.meshRef))models.set(a.meshRef,mesh);
      const status=a.levelIndex===null?"outside-level":mesh.status;
      return {...a,id,status,instance};
    });
    const count=pred=>rows.filter(pred).length;
    return {map:meta(p),levelRef,issues:p.issues,actors:rows,models:[...models.values()],
      summary:{actors:rows.length,inLevel:count(a=>a.levelIndex!==null),
        located:count(a=>a.location),resolved:count(a=>["external","local"].includes(a.status)),
        invalid:count(a=>a.error),instances:count(a=>a.instance?.status==="local")}};
  });
  return {schemaVersion:1,geometryDecoded:false,transformsReviewed:false,
    packages:packages.map(meta),regions};
}

export function loadInventory(root,sources=null,client=clientRoot(root),sizes=null){
  if(!client)throw Error("Выберите клиент в настройках редактора");
  const maps=[],warnings=[];
  for(const file of ["17_22.unr","17_23.unr"]){
    try{maps.push(scanMap(read(clientFile("Maps/"+file,client)),file));}
    catch(err){warnings.push(file+" · "+(err.code??err.message));}
  }
  if(!maps.length)throw Error(warnings.join(", "));
  const wanted=new Set();
  for(const {actors,p} of maps)for(const a of actors){
    const name=p.imports[-a.meshRef-1]?.path;
    if(name)wanted.add(key(name.split(".")[0]));
  }
  const packages=[];
  const dir=clientFile("StaticMeshes",client);
  let files=[];
  try{files=fs.readdirSync(dir).sort();}
  catch{warnings.push("Нет доступа к каталогу StaticMeshes");}
  for(const file of files){
    if(!/\.usx$/i.test(file)||!wanted.has(key(packageName(file))))continue;
    try{
      let decoded;
      const p=scanPackage(read(clientFile("StaticMeshes/"+file,client)),file,{
        textureMetadata:false,onPackage:raw=>{decoded=raw.data.length;}
      });
      if(p.issues.length)throw Error("Invalid package references");
      if(!packages.some(q=>key(q.package)===key(p.package)&&q.sha256===p.sha256)){
        packages.push(p);
        sources?.set(p.sha256,path.join(dir,file));
        sizes?.set(p.sha256,{bytes:p.bytes,decoded});
      }
    }catch(err){
      warnings.push(file+" · "+(err.code??err.message));
    }
  }
  return {...inventory(maps,packages),warnings};
}

// Only summaries and signed references go to the localhost inspector.
// Raw tag bytes and the package data stay on the developer's computer.
export function inspectorData(report){
  return {...report,regions:report.regions.map(region=>({...region,
    actors:region.actors.map(({tags,frameHex,rawHex,...row})=>row)}))};
}

if(process.argv[1]&&pathToFileURL(process.argv[1]).href===import.meta.url){
  const root=fileURLToPath(new URL("../../",import.meta.url));
  const report=loadInventory(root);
  for(const r of report.regions)console.log(r.map.file,r.summary);
  for(const warning of report.warnings)console.warn(warning);
  if(process.argv[2])fs.writeFileSync(process.argv[2],JSON.stringify(report)+"\n",{flag:"wx"});
  if(report.warnings.length||report.regions.some(r=>r.summary.invalid||r.issues.length||r.summary.inLevel!==r.summary.actors))
    process.exitCode=1;
}
