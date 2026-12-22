import {materialFile} from "./content-tree.mjs";
import {compileGraph} from "./material-store.mjs";
import {materialOp} from "./texture-levels.mjs";
import {plan as validateGraph} from "../web/material-model.mjs";
const digest=/^[a-f0-9]{64}$/;
function check(ok){if(!ok)throw Error("Повреждена сборка материалов Static Mesh");}

// Only use populated L2M1 ranges. Check the actual object reference before
// applying an automatically inferred binding to an otherwise untextured model.
export function meshSlots(bytes,mesh){
  check(bytes.length>=48&&bytes.toString("ascii",0,4)==="L2M1"&&
    bytes.readBigUInt64LE(4)===BigInt("0x"+mesh.id));
  const count=bytes.readUInt32LE(20),slots=[];
  check(count===mesh.links.length&&count<=1024&&48+24*count<=bytes.length);
  for(let slot=0;slot<count;slot++){
    const at=48+24*slot,l=mesh.links[slot];
    check(bytes.readUInt32LE(at)===slot&&l.slot===slot);
    if(!bytes.readUInt32LE(at+8))continue;
    const id=bytes.readBigUInt64LE(at+16);
    check(l.targetId?bytes.readUInt32LE(at+12)===1&&id===BigInt("0x"+l.targetId):
      bytes.readUInt32LE(at+12)===0&&id===0n);
    slots.push(slot);
  }
  return slots;
}
// Send one dependency closure. Only the images reached by the native walk
// participate in the output resolution and texture budget.
export function sourceGraph(asset,byId,files,clips,edits,inputs){
  const assets=Object.create(null),images=new Map();
  const pending=[asset];
  while(pending.length){
    const a=pending.pop();
    if(!a||assets[a.id])continue;
    const {id,kind,classPath,path,ir,links=[],surface,procedural}=a;
    const row=assets[id]={id,kind,classPath,path,ir,links,surface,procedural};
    // Preserve the preview's final bit in serialized TexPanner profiles.
    const yaw=ir?.tags?.find(t=>t.name==="PanDirection")?.value?.[1];
    if(Number.isFinite(yaw)){
      const rad=yaw*Math.PI/32768;
      row.direction=[Math.cos(rad),Math.sin(rad)];
    }
    const edit=edits?.get(id);
    if(a!==asset&&edit?.source?.id===id&&edit.source.hash===a.packageHash&&edit.source.ref===a.ref){
      row.edited=validateGraph(edit.graph);
    }else if(kind==="texture"){
      const image=key=>{
        const t=byId.get(key),hash=files.get(key)?.sha256;
        if(t?.kind!=="texture"||!t.surface||t.surface.format==="G16"||!digest.test(hash))return null;
        images.set(hash,t.surface);
        return hash;
      };
      const clip=clips.get(id);
      row.sample=clip?{fps:clip.fps,loop:clip.loop,loopStart:clip.loopStart,frames:clip.frames.map(image)}:{image:image(id)};
    }else for(const link of links)pending.push(byId.get(link.targetId));
  }
  const graph=materialOp("sourceGraph",assets,asset.id);
  for(const key of graph.images){
    if(!images.has(key))throw Error("Нет цветовой текстуры");
    inputs.set(key,images.get(key));
  }
  const compiled=compileGraph(graph);
  if(compiled.sampled){
    graph.size=256;
    graph.notes.push("Вложенное движение UV запекается в цикл из "+compiled.sampled.count+" кадров");
  }
  if(compiled.maskUV!=null)graph.notes.push("Маска использует отдельный канал UV"+compiled.maskUV+".");
  if(compiled.missingUV)graph.notes.push("Для этих слоёв разные UV пока доступны только для редактирования.");
  if(compiled.secondaryUV!=null)graph.notes.push("Второй слой использует UV"+compiled.secondaryUV+". Образец показывает общую развёртку.");
  if(compiled.uvChannel)graph.notes.push("Секция требует UV"+compiled.uvChannel+". Проверьте каналы модели перед назначением.");
  return {graph,compiled};
}

export async function withMeshMaterials(root,snapshot){
  return JSON.parse(materialFile(root,"editor-decorate",JSON.stringify(snapshot)));
}
