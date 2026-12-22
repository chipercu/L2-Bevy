// Compile immutable source graphs once. User material documents stay separate.
import fs from "node:fs";
import path from "node:path";
import {createHash,randomUUID} from "node:crypto";
import {withMaterialStream} from "./material-stream.mjs";
import {meshInputs,bindingBatch,unassigned} from "./content-tree.mjs";
import {library,compileGraph,encodeMap,withBindings,editorInput} from "./material-store.mjs";
import {materialOp,levelFile,textureDir,decodeLevels} from "./texture-levels.mjs";
import {plan as validateGraph} from "../web/material-model.mjs";

const sha=b=>createHash("sha256").update(b).digest("hex");
const digest=/^[a-f0-9]{64}$/;
const cache=root=>path.join(root,"assets/textures");
const pending=new Map();
// Bound retained descriptors to the latest scene and latest full catalog.
const lastIndex=new Map();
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

async function build(root,snapshot,animations,key){
  const {byId,files}=meshInputs(root,snapshot.revision);
  const clips=new Map(animations.map(c=>[c.entry,c]));
  const meshes={},materials={},issues={},notes={},generated=new Set(),requests=new Map();
  const stats={slots:0,graphs:0,upgraded:0,recovered:0,unassigned:0,missing:0,rgb:0};
  const needed=[];
  for(const m of snapshot.models){
    const a=byId.get(m.assetId);
    check(a?.kind==="mesh"&&m.game?.digest===files.get(a.id)?.sha256&&digest.test(m.game.digest));
    let slots=a.surface?.slots;
    if(!slots){
      const data=fs.readFileSync(path.join(root,"assets/meshes",m.game.digest+".l2m"));
      check(sha(data)===m.game.digest);
      slots=meshSlots(data,a);
    }
    for(const slot of slots){
      const l=a.links[slot],t=byId.get(l.targetId);
      stats.slots++;
      if(unassigned(l)){stats.unassigned++;continue;}
      if(a.surface&&t?.kind==="texture")continue;
      needed.push({a,m,slot,t});
      if(t?.kind==="material")requests.set(t.id,t);
    }
  }
  // Limit concurrent Rust jobs and retain only the small descriptors.
  const queue=requests.values(),results=new Map();
  const worker=()=>withMaterialStream(root,async request=>{
    for(const t of queue)results.set(t.id,await compileMap(root,t,byId,files,clips,null,false,request));
  });
  await Promise.all([worker(),worker()]);
  const batch=bindingBatch(byId,files);
  const decisions=materialOp("meshSlots",needed.map(({a,m,slot,t})=>{
    const r=results.get(t?.id),binding=r?.binding;
    const fallback=!!(t?.surface&&files.get(t.id)?.sha256&&t.surface.format!=="G16");
    return {bound:!!binding,layer:binding?.layers?.[0],colors:!!m.game.colors,uvSets:m.uvSets,
      channels:[binding?.uvChannel,binding?.secondaryUV,binding?.maskUV],existing:!!a.surface,
      fallback,transparent:!!(fallback&&t.kind==="texture"&&t.surface.hasAlpha),
      ir:fallback&&t.surface.hasAlpha?{direct:t.ir?.direct,tags:t.ir?.tags}:undefined,
      reason:r?.reason??a.links[slot].status,message:r?.message};
  }));
  for(const [i,{a,slot,t}] of needed.entries()){
    const entry=meshes[a.id]??={slots:{},surfaces:[],missing:[]};
    const r=results.get(t?.id);
    const {action,channel,reason,label}=decisions[i];
    if(channel!==undefined)issues[a.id+":"+slot]={id:t.id,reason:"uv",channel};
    if(action==="graph"){
      materials[t.id]=r.binding;
      if(r.generated)generated.add(r.binding.digest);
      if(r.notes.length)notes[t.id]=r.notes;
      entry.slots[slot]=t.id;
      stats.graphs++;
      if(a.surface)stats.upgraded++;
      else stats.recovered++;
    }else if(action!=="keep"){
      if(action==="surface"||action==="rgb"){
        if(action==="rgb"){
          // Only RGB is known. The editor identifies this explicitly.
          entry.surfaces.push({slot,id:t.id,texture:t.id,digest:files.get(t.id).sha256,preview:"textureRgb"});
          stats.rgb++;
        }else batch.add(entry.surfaces,a,slot);
        stats.recovered++;
      }else{
        entry.missing.push(slot);
        issues[a.id+":"+slot]={id:t?.id,reason,message:label};
        stats.missing++;
      }
    }
    if(!entry.surfaces.length&&!entry.missing.length&&!Object.keys(entry.slots).length)delete meshes[a.id];
  }
  batch.flush();
  return {key,stats,meshes,materials,generated:[...generated],issues,notes};
}

export function applyMeshDefaults(snapshot,index){
  for(const m of snapshot.models){
    const row=index.meshes[m.assetId];
    if(!row)continue;
    if(row.surfaces.length){
      m.game.surfaces=row.surfaces.map(s=>({...s}));
      m.game.partial=true;
    }
    if(row.missing.length){
      m.game.missing=row.missing;
      for(const slot of row.missing){
        const issue=index.issues?.[m.assetId+":"+slot];
        if(issue){
          (m.game.materialIssues??={})[slot]=issue.message??issue.reason;
        }
      }
    }
    for(const [slot,id] of Object.entries(row.slots)){
      const binding=index.materials[id];
      check(binding?.sourceId===id&&digest.test(binding.digest));
      (m.overrides??={})[slot]??=binding;
    }
  }
  snapshot.autoMaterials=index.stats;
  return snapshot;
}

// Invalidate only the parents of edited Content nodes. Explicit assignments
// and pinned parent documents take precedence in withBindings().
async function applyNested(root,snapshot,entries,animations){
  const {byId,files}=meshInputs(root,snapshot.revision);
  const edits=new Map(entries.filter(m=>{
    const node=byId.get(m.id);
    return node?.kind==="material"&&node.packageHash===m.source.hash&&node.ref===m.source.ref;
  }).map(m=>[m.id,m]));
  if(!edits.size)return;
  const parents=new Map();
  for(const node of byId.values())if(node.kind==="material"&&!edits.has(node.id)){
    for(const {targetId} of node.links){
      if(!targetId)continue;
      if(!parents.has(targetId))parents.set(targetId,new Set());
      parents.get(targetId).add(node.id);
    }
  }
  const affected=new Set(edits.keys());
  for(const id of affected)for(const p of parents.get(id)??[])affected.add(p);
  const results=new Map(),clips=new Map(animations.map(c=>[c.entry,c]));
  const skipped={};
  for(const m of snapshot.models){
    const mesh=byId.get(m.assetId);
    for(const {targetId:id,slot} of mesh.links){
      if(!affected.has(id)||edits.has(id))continue;
      if(!results.has(id))results.set(id,await compile(root,byId.get(id),byId,files,clips,edits));
      const r=results.get(id);
      if(r.reason==="unused")continue;
      const problem=!r.binding?r.message??r.reason:
        Math.max(r.binding.uvChannel??0,r.binding.secondaryUV??0,r.binding.maskUV??0)>=(m.uvSets??1)?"Нет подходящих UV":
        [-4,-7,-10,-15,-16,-17].includes(r.binding.layers?.[0])&&!m.game.colors?"Нет цвета вершин":null;
      if(problem){
        skipped[id]=problem;
        (m.game.materialIssues??={})[slot]="Вложенная правка не применена · "+problem;
        continue;
      }
      if(m.game.materialIssues)delete m.game.materialIssues[slot];
      (m.overrides??={})[slot]=r.binding;
      if(m.game.missing)m.game.missing=m.game.missing.filter(k=>k!==slot);
    }
  }
  if(Object.keys(skipped).length)snapshot.nestedIssues=skipped;
}

// A new snapshot, imported vertex streams or edited source sequence invalidates
// the automatic profiles. Per-slot assignments never enter this cache.
export async function withMeshMaterials(root,snapshot){
  const revision=snapshot.revision;
  if(!revision||!snapshot.models.some(m=>m.game))return withBindings(root,snapshot);
  check(digest.test(revision));
  const attributes=path.join(root,"content/.registry/attributes",revision+".json");
  const animations=(library(root).animations??[]).filter(c=>c.source?.length);
  const key=sha(JSON.stringify([6,revision,fs.existsSync(attributes)?sha(fs.readFileSync(attributes)):null,animations]));
  // Even within one revision the set of maps can change. Separate in-flight
  // builds as well as completed entries, regardless of request order.
  const scope=snapshot.regions?"scene":"catalog";
  const selection=sha(JSON.stringify(snapshot.models.map(m=>m.assetId).sort()));
  const dir=cache(root),job=path.join(dir,key,scope,selection);
  fs.mkdirSync(dir,{recursive:true});
  const previous=lastIndex.get(scope);
  let index=previous?.job===job?previous.index:null;
  if(!index||index.generated.some(hash=>!fs.existsSync(path.join(dir,hash+".ktx2")))){
    if(!pending.has(job))pending.set(job,build(root,snapshot,animations,key).finally(()=>pending.delete(job)));
    index=await pending.get(job);
    lastIndex.set(scope,{job,index});
  }
  // Overrides and missing slots can be edited independently on each request.
  applyMeshDefaults(snapshot,structuredClone(index));
  const edits=library(root).materials.filter(m=>m.source);
  if(edits.length)await applyNested(root,snapshot,edits,animations);
  return withBindings(root,snapshot);
}
