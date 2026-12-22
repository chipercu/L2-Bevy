// Compile immutable source graphs once. User material documents stay separate.
import fs from "node:fs";
import path from "node:path";
import {createHash,randomUUID} from "node:crypto";
import {withMaterialStream} from "./material-stream.mjs";
import {materialFile} from "./content-tree.mjs";
import {compileGraph,encodeMap,editorInput} from "./material-store.mjs";
import {materialOp,levelFile,textureDir,decodeLevels} from "./texture-levels.mjs";
import {plan as validateGraph} from "../web/material-model.mjs";

const sha=b=>createHash("sha256").update(b).digest("hex");
const digest=/^[a-f0-9]{64}$/;
const cache=root=>path.join(root,"assets/textures");
function check(ok){if(!ok)throw Error("Повреждена сборка материалов Static Mesh");}
function write(file,bytes){
  const tmp=file+"."+randomUUID()+".tmp";
  fs.writeFileSync(tmp,bytes,{flag:"wx"});
  fs.renameSync(tmp,file);
}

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
export async function compile(root,asset,byId,files,clips,edits,world=false){
  return withMaterialStream(root,request=>compileMap(root,asset,byId,files,clips,edits,world,request));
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

async function compileMap(root,asset,byId,files,clips,edits,world,request){
  const inputs=new Map();
  let graph,lowered;
  try{({graph,compiled:lowered}=sourceGraph(asset,byId,files,clips,edits,inputs));}
  catch(e){return {reason:"graph",message:e.message};}
  if(edits&&!graph.applied.length)return {reason:"unused"};
  const {color,profile,animation,layers,extra,uvChannel,secondaryUV,maskUV}=lowered;
  const plan=materialOp("compileMap",lowered,Object.fromEntries(inputs),{
    legacy:!!(!world&&asset.surface),edited:!!edits,size:graph.size
  });
  if(plan.reason||plan.legacy)return plan;
  let {alpha,hash}=plan;
  if(!hash){
    const {side,raw}=plan,count=raw.length;
    const original=new Map();
    function levels(key){
      if(!original.has(key)){
        const meta=inputs.get(key);
        if(!meta&&edits){
          const packet=editorInput(root,key);
          const levels=[{w:packet.readUInt32LE(),h:packet.readUInt32LE(4),pixels:packet.subarray(8)}];
          original.set(key,levels);
          return levels;
        }
        const data=fs.readFileSync(levelFile(textureDir(root),meta));
        check(sha(data)===key);
        original.set(key,decodeLevels(data,meta));
      }
      return original.get(key);
    }
    const read=key=>{
      const [{w,h,pixels}]=levels(key);
      const head=Buffer.alloc(8);
      head.writeUInt32LE(w);head.writeUInt32LE(h,4);
      return Buffer.concat([head,pixels]);
    };
    const {bytes,alpha:transparent}=await request.texture(side,count,!!layers,i=>{
      const order=extra&&i?extra[i-1]:color;
      const key=raw[i];
      if(!key)return encodeMap(order,side,i,read);
      const header=Buffer.alloc(8);
      header.write("RAW1");
      header.writeUInt32LE(side,4);
      return Buffer.concat([header,...levels(key).map(m=>m.pixels)]);
    });
    alpha||=transparent;
    hash=sha(bytes);
    const file=path.join(cache(root),hash+".ktx2");
    if(!fs.existsSync(file)||sha(fs.readFileSync(file))!==hash)write(file,bytes);
  }
  if(profile?.[26]===-1)profile[26]=asset.classPath==="Engine.Shader"?0:alpha?2:0;
  return {binding:{sourceId:asset.id,digest:hash,alpha,profile,animation,layers,uvChannel,secondaryUV,maskUV},
    generated:hash!==plan.original,notes:graph.notes};
}

export async function withMeshMaterials(root,snapshot){
  return JSON.parse(materialFile(root,"editor-decorate",JSON.stringify(snapshot)));
}
