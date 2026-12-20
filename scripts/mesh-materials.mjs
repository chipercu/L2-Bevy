// Compile immutable source graphs once. User material documents stay separate.
import fs from "node:fs";
import path from "node:path";
import {createHash,randomUUID} from "node:crypto";
import {execFile} from "node:child_process";
import {meshInputs,slotSurface} from "./asset-library.mjs";
import {library,encodeMap,withBindings} from "./material-store.mjs";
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
    const run=execFile(path.join(root,"data/editor-tools/asset-index.exe"),["--material-map"],
      {windowsHide:true,timeout:30000,encoding:"buffer",maxBuffer:4*size*size+1024},(error,out)=>{
        if(error||out.length!==4*size*size)reject(error??Error("Неверный размер карты"));
        else resolve(out);
      });
    run.stdin.on("error",()=>{});
    run.stdin.end(bytes);
  });
}
const single=nodes=>nodes.length===2&&["texture","animated"].includes(nodes[0].type)&&
  nodes[1].inputs[1]===null?nodes[0]:null;

async function compile(root,asset,byId,files,clips){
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
  });}catch(e){return {reason:"graph",message:e.message};}
  const {color,profile,animation,layers,extra,missingUV,normal}=lower(graph);
  if(missingUV)return {reason:"uv"};
  if(normal)return {reason:"normal"};
  // Prefer existing verified simple profiles, including emissive and animated surfaces.
  if(asset.surface&&!layers&&!color.at(-1).inputs[1]&&!profile?.slice(0,4).some(Boolean)&&profile?.[26]!==4)
    return {legacy:true};
  // A single unmodified map needs no resampling and no additional KTX2.
  const direct=single(color);
  const base=direct&&inputs.get(direct.image??direct.frames[0]);
  let alpha=!!base?.hasAlpha,hash=direct?.image;
  if(!hash||layers||animation){
    const side=Math.min(1024,Math.max(128,...[...inputs.values()].flatMap(s=>[s.width,s.height])));
    const count=animation?.count??layers?.[2]??1;
    if(count*side*side*4>64*1024*1024)return {reason:"budget"};
    const original=new Map();
    function levels(key){
      if(!original.has(key)){
        const meta=inputs.get(key);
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
  return {binding:{sourceId:asset.id,digest:hash,alpha,profile,animation,layers},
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
    const vertex=[-4,-7].includes(r?.binding?.layers?.[0]);
    if(r?.binding&&(!vertex||m.game.colors)){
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
        const reason=vertex?"vertex":r?.reason??a.links[slot].status;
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
    if(row.missing.length)m.game.missing=row.missing;
    for(const [slot,id] of Object.entries(row.slots)){
      const binding=index.materials[id];
      check(binding?.sourceId===id&&digest.test(binding.digest));
      (m.overrides??={})[slot]??=binding;
    }
  }
  snapshot.autoMaterials=index.stats;
  return snapshot;
}

// A new snapshot, imported vertex streams or edited source sequence invalidates
// the automatic profiles. Per-slot assignments never enter this cache.
export async function withMeshMaterials(root,snapshot){
  const revision=snapshot.revision;
  if(!revision||!snapshot.models.some(m=>m.game))return withBindings(root,snapshot);
  check(digest.test(revision));
  const attributes=path.join(root,"content/.registry/attributes",revision+".json");
  const animations=(library(root).animations??[]).filter(c=>c.source?.length);
  const key=sha(JSON.stringify([1,revision,fs.existsSync(attributes)?sha(fs.readFileSync(attributes)):null,animations]));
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
  return withBindings(root,applyMeshDefaults(snapshot,index));
}
