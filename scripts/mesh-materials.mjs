// Compile immutable source graphs once. User material documents stay separate.
import fs from "node:fs";
import path from "node:path";
import {createHash,randomUUID} from "node:crypto";
import {execFile} from "node:child_process";
import {meshInputs,slotSurface} from "./asset-library.mjs";
import {library,encodeMap,withBindings,editorInput} from "./material-store.mjs";
import {directMode,unassigned} from "./mesh-surfaces.mjs";
import {levelFile,textureDir,decodeLevels} from "./texture-levels.mjs";
import {animationArray,texture2D} from "./terrain-mips.mjs";
import {importGraph} from "../web/material-import.mjs";
import {lower} from "../web/material-model.mjs";

const sha=b=>createHash("sha256").update(b).digest("hex");
const digest=/^[a-f0-9]{64}$/;
const cache=root=>path.join(root,"content/.registry/mesh-materials");
const pending=new Map();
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
function render(root,bytes,size){
  return new Promise((resolve,reject)=>{
    const run=execFile(path.join(root,".local/editor-tools/asset-index.exe"),["--material-map"],
      {windowsHide:true,timeout:30000,encoding:"buffer",maxBuffer:4*size*size+1024},(error,out)=>{
        if(error||out.length!==4*size*size)reject(error??Error("Неверный размер карты"));
        else resolve(out);
      });
    run.stdin.on("error",()=>{});
    run.stdin.end(bytes);
  });
}
const single=nodes=>nodes.length===2&&["texture","animated"].includes(nodes[0].type)&&
  nodes[1].inputs[1]===null&&[1,1,0,0,0].every((v,i)=>nodes[0].values[i]===v)?nodes[0]:null;

export async function compile(root,asset,byId,files,clips,edits,world=false){
  const inputs=new Map();
  function image(id){
    const t=byId.get(id),key=files.get(id)?.sha256;
    if(t?.kind!=="texture"||!t.surface||t.surface.format==="G16"||!digest.test(key))throw Error("Нет цветовой текстуры");
    inputs.set(key,t.surface);
    return key;
  }
  let graph;
  try{graph=await importGraph(asset,byId,async t=>{
    const clip=clips.get(t.id);
    return clip?{...clip,frames:clip.frames.map(image)}:{image:image(t.id)};
  },undefined,edits);}catch(e){return {reason:"graph",message:e.message};}
  if(edits&&!graph.applied)return {reason:"unused"};
  const {color,profile,animation,layers,extra,uvChannel,secondaryUV,maskUV,missingUV,normal}=lower(graph);
  if(missingUV)return {reason:"uv"};
  if(normal)return {reason:"normal"};
  // Prefer existing verified simple profiles, including emissive and animated surfaces.
  if(!world&&!edits&&!uvChannel&&asset.surface&&!layers&&!color.at(-1).inputs[1]&&!profile?.slice(0,4).some(Boolean)&&profile?.[26]!==4)
    return {legacy:true};
  // A single unmodified map needs no resampling and no additional KTX2.
  const direct=single(color);
  const base=direct&&inputs.get(direct.image??direct.frames[0]);
  let alpha=!!base?.hasAlpha,hash=base&&direct?.image;
  if(!hash||layers||animation){
    const sequence=layers?.[0]===-23||color.some(n=>["sequence","fire","sampleUV"].includes(n.type));
    const side=Math.min(sequence?256:1024,Math.max(edits?graph.size:128,...[...inputs.values()].flatMap(s=>[s.width,s.height])));
    const count=animation?.count??layers?.[2]??1;
    if(count*side*side*4>64*1024*1024)return {reason:"budget"};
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
    const maps=[];
    for(let i=0;i<count;i++){
      const order=extra&&i?extra[i-1]:color;
      const source=single(order),key=source?.image??source?.frames?.[i];
      const meta=inputs.get(key);
      if(meta?.width===side&&meta.height===side)maps.push(levels(key));
      else maps.push([{w:side,h:side,pixels:await render(root,encodeMap(order,side,i,read),side)}]);
      if(!layers||!i)alpha||=maps[i][0].pixels.some((v,k)=>k%4===3&&v!==255);
    }
    const bytes=count>1?animationArray(maps):texture2D(maps[0]);
    hash=sha(bytes);
    const file=path.join(cache(root),hash+".ktx2");
    if(!fs.existsSync(file)||sha(fs.readFileSync(file))!==hash)write(file,bytes);
  }
  if(profile?.[26]===-1)profile[26]=asset.classPath==="Engine.Shader"?0:alpha?2:0;
  return {binding:{sourceId:asset.id,digest:hash,alpha,profile,animation,layers,uvChannel,secondaryUV,maskUV},
    generated:hash!==direct?.image,notes:graph.notes};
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
  async function worker(){
    for(const t of queue)results.set(t.id,await compile(root,t,byId,files,clips));
  }
  await Promise.all([worker(),worker()]);
  for(const {a,m,slot,t} of needed){
    const entry=meshes[a.id]??={slots:{},surfaces:[],missing:[]};
    const r=results.get(t?.id);
    const vertex=[-4,-7,-10,-15,-16,-17].includes(r?.binding?.layers?.[0]);
    const channel=Math.max(r?.binding?.uvChannel??0,r?.binding?.secondaryUV??0,r?.binding?.maskUV??0);
    const missingUV=channel>=(m.uvSets??1);
    if(missingUV)issues[a.id+":"+slot]={id:t.id,reason:"uv",channel};
    if(r?.binding&&!missingUV&&(!vertex||m.game.colors)){
      materials[t.id]=r.binding;
      if(r.generated)generated.add(r.binding.digest);
      if(r.notes.length)notes[t.id]=r.notes;
      entry.slots[slot]=t.id;
      stats.graphs++;
      if(a.surface)stats.upgraded++;
      else stats.recovered++;
    }else if(!a.surface){
      if(t?.surface&&files.get(t.id)?.sha256&&t.surface.format!=="G16"){
        if(t.kind==="texture"&&t.surface.hasAlpha&&directMode(t)==="unresolved"){
          // Only RGB is known. The editor identifies this explicitly.
          entry.surfaces.push({slot,id:t.id,texture:t.id,digest:files.get(t.id).sha256,preview:"textureRgb"});
          stats.rgb++;
        }else entry.surfaces.push(slotSurface(a,slot,byId,files));
        stats.recovered++;
      }else{
        const reason=missingUV?"uv":vertex?"vertex":r?.reason??a.links[slot].status;
        entry.missing.push(slot);
        issues[a.id+":"+slot]={id:t?.id,reason,message:r?.message};
        stats.missing++;
      }
    }
    if(!entry.surfaces.length&&!entry.missing.length&&!Object.keys(entry.slots).length)delete meshes[a.id];
  }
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
          const label={uv:"Нет подходящих UV",vertex:"Нет цвета вершин","missing-package":"Не найден пакет",
            "missing-object":"Не найден объект","class-mismatch":"Не совпадает класс объекта",budget:"Превышен лимит карты"};
          (m.game.materialIssues??={})[slot]=issue.message??label[issue.reason]??issue.reason;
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
  const dir=cache(root),file=path.join(dir,key+".index");
  async function ensure(){
    fs.mkdirSync(dir,{recursive:true});
    if(fs.existsSync(file)){
      const raw=fs.readFileSync(file);
      if(raw.length>65&&sha(raw.subarray(65))===raw.toString("ascii",0,64)){
        const data=JSON.parse(raw.subarray(65));
        if(data.key===key&&data.generated.every(id=>digest.test(id)&&fs.existsSync(path.join(dir,id+".ktx2"))))return data;
      }
    }
    const index=await build(root,snapshot,animations,key);
    const bytes=Buffer.from(JSON.stringify(index));
    write(file,Buffer.concat([Buffer.from(sha(bytes)+"\n"),bytes]));
    return index;
  }
  if(!pending.has(file))pending.set(file,ensure().finally(()=>pending.delete(file)));
  const index=await pending.get(file);
  applyMeshDefaults(snapshot,index);
  const edits=library(root).materials.filter(m=>m.source);
  if(edits.length)await applyNested(root,snapshot,edits,animations);
  return withBindings(root,snapshot);
}
