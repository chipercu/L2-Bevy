// Test fixtures for the native batch protocol and legacy catalogs.
import {registry,history} from "./content-tree.mjs";
import {materialOp} from "./texture-levels.mjs";
const MiB=1024*1024;
function check(ok,message="Неверный ответ пакетного импортёра"){
  if(!ok)throw Error(message);
}

// Transfer only the reachable shader, combiner and leaf records.
// The native resolver selects typed edges and orders the worker requests.
function graphAssets(byId,ids,cache){
  const assets=Object.create(null),visited=new Map();
  function visit(id,depth){
    const a=byId.get(id);
    if(!a||visited.get(id)>=depth)return;
    visited.set(id,depth);
    if(!assets[id]){
      const {kind,file,classPath,path,packageHash,ref,ir,links}=a;
      assets[id]={id,dependencies:a.dependencies??[],kind,file,classPath,path,packageHash,ref,ir:{status:ir?.status,direct:ir?.direct,tags:ir?.tags},links,cached:cache?.get(id)??0};
    }
    if(depth&&a.kind==="material")for(const link of a.links??[])visit(link.targetId,depth-1);
  }
  for(const id of ids)visit(id,2);
  return assets;
}
export function shaderSurface(a,record,byId){
  const assets=record.type==="layerPreview"?graphAssets(byId,[a.id]):{};
  return materialOp("resolveSurface",a,assets,record);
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


export function publishMeshes(root,workspace,catalog){
  return registry(workspace,["--publish-meshes"],JSON.stringify(catalog));
}
export function rebuildLibrary(root,workspace=root){
  const {current}=history(workspace);
  buildLibrary(workspace);
  check(history(workspace).current===current);
  return current;
}
export function buildLibrary(root){
  return registry(root,["--restore-library"]);
}
export function migrateLibrary(root,workspace=root){
  const result=registry(workspace,["--migrate-meshes"]);
  return result==="false"?false:result;
}
