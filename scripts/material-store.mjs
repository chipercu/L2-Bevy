// Local editor only. The browser supplies IDs, never paths or shader text.
import {readLevels,textureDir} from "./texture-levels.mjs";
import fs from "node:fs";
import path from "node:path";
import {randomUUID,createHash} from "node:crypto";
import {lower} from "../web/material-model.mjs";
import {texture2D} from "./terrain-mips.mjs";
import {syncTree} from "./content-tree.mjs";
import {libraryCatalog} from "./asset-library.mjs";

const sha=b=>createHash("sha256").update(b).digest("hex");
const digest=/^[a-f0-9]{64}$/;
const key=/^(?:b:\d{1,7}\/\d{1,7}|m:[a-f0-9]{16}:(?:0|[1-9]\d{0,2}|10[01]\d|102[0-3]))$/;
function check(ok,msg="Неверные данные материала"){if(!ok)throw Error(msg);}
const folder=root=>path.join(process.env.L2_BSP_PROJECT_DIR||path.join(root,"content/.registry"),"material-editor");
function file(root,id,ext){
  check(digest.test(id));
  return path.join(folder(root),id+ext);
}
function blob(root,bytes,ext){
  const id=sha(bytes),dest=file(root,id,ext);
  fs.mkdirSync(folder(root),{recursive:true});
  if(!fs.existsSync(dest))fs.writeFileSync(dest,bytes,{flag:"wx"});
  else check(sha(fs.readFileSync(dest))===id,"Повреждён ресурс материала");
  return id;
}
const index=root=>path.join(folder(root),"library.json");
export function library(root){
  if(!fs.existsSync(index(root)))return {schema:1,revision:0,materials:[],bindings:{}};
  const state=JSON.parse(fs.readFileSync(index(root),"utf8"));
  check(state.schema===1&&Number.isSafeInteger(state.revision)&&Array.isArray(state.materials)&&state.bindings);
  return state;
}
export function assignments(state){
  const byId=new Map(state.materials.map(m=>[m.id,m]));
  const result={};
  for(const [target,id] of Object.entries(state.bindings)){
    const m=byId.get(id);
    check(key.test(target)&&m&&digest.test(m.digest));
    result[target]={id,digest:m.digest,ref:m.ref,size:m.graph.size,alpha:m.alpha,...(m.profile?{profile:m.profile,normal:m.normal}:{})};
  }
  return result;
}
function linkedMaterials(state,assets){
  const links={};
  const edits=new Map(state.materials.filter(m=>m.source).map(m=>[m.id,m.source]));
  if(!edits.size)return links;
  const nodes=new Map(assets.map(a=>[a.id,a]));
  for(const mesh of assets)if(mesh.kind==="mesh"){
    for(const {targetId,slot} of mesh.links){
      const source=edits.get(targetId);
      if(source&&matchesSource(nodes.get(targetId),source)&&Number.isInteger(slot))
        links["m:"+mesh.id+":"+slot]=targetId;
    }
  }
  return links;
}
function matchesSource(node,source){
  return node?.kind==="material"&&source?.id===node.id&&digest.test(node.packageHash)&&
    source.hash===node.packageHash&&source.ref===node.ref;
}
function checkSource(root,source){
  const node=libraryCatalog(root).registry?.assets.find(a=>a.id===source.id);
  check(matchesSource(node,source),"Исходный материал изменился. Обновите каталог.");
  return {id:node.id,hash:node.packageHash,ref:node.ref};
}
function projectTargets(root,state,assets){
  if(!state.materials.some(m=>m.source))return assignments(state);
  const automatic=linkedMaterials(state,assets??libraryCatalog(root).registry?.assets??[]);
  return assignments({...state,bindings:{...automatic,...state.bindings}});
}
export function withBindings(project,snapshot){
  const models=new Map(snapshot.models.map(m=>[m.assetId,m]));
  for(const [target,binding] of Object.entries(projectTargets(project,library(project),snapshot.registry?.assets))){
    const [kind,id,slot]=target.split(":");
    const model=models.get(id);
    if(kind==="m"&&model)(model.overrides??={})[slot]=binding;
  }
  return snapshot;
}
// Small, transient 128px scene samples. Never used by pack() or the publisher.
const drafts=new Map();
export function sceneImage(root,id){
  for(const draft of drafts.values())if(draft.root===root){
    if(id===draft.ref||id===draft.digest)return draft.color;
    if(draft.detail&&(id===draft.ref+0x10000000||id===draft.normal))return draft.detail;
  }
}
function cacheSample(root,w,pixels,map,profile){
  const alpha=pixels.some((v,i)=>i%4===3&&v!==255);
  if(profile?.[26]===-1)profile[26]=alpha?2:0;
  const bake=pixels=>texture2D([{w,h:w,pixels}]);
  const color=bake(pixels),detail=map?bake(map):null;
  const digest=sha(color),normal=detail?sha(detail):null;
  const ref=0x10000000+parseInt(sha(JSON.stringify(["sample",digest,normal,profile])).slice(0,7),16);
  const entry={digest,normal,profile,ref,size:w,alpha};
  drafts.delete(ref);drafts.set(ref,{root,...entry,color,detail});
  if(drafts.size>32)drafts.delete(drafts.keys().next().value);
  return entry;
}
export function overrideImage(root,id){
  const p=file(root,id,".ktx2");
  if(!fs.existsSync(p))return;
  const b=fs.readFileSync(p);
  check(sha(b)===id,"Повреждена текстура материала");
  return b;
}
export function overrideBsp(root,table,ref){
  const normal=ref>=0x20000000;
  const m=Object.values(table).find(v=>v.ref+(normal?0x10000000:0)===ref);
  const key=normal?m?.normal:m?.digest;
  if(key)return overrideImage(root,key);
}

const codes=["color","texture","checker","multiply","add","mix","channel","output","subtract"];
function encode(root,order,size){
  const indices=new Map();
  const header=Buffer.alloc(12);
  header.write("MAT1");
  header.writeUInt32LE(size,4);
  header.writeUInt32LE(order.length,8);
  const parts=[header];
  let bytes=12;
  for(const [i,n] of order.entries()){
    const row=Buffer.alloc(32);
    check(codes.includes(n.type));row[0]=codes.indexOf(n.type);
    row.fill(255,1,4);
    n.inputs.forEach((id,k)=>{if(id!==null)row[k+1]=indices.get(id);});
    indices.set(n.id,i);
    let p=4,c=24;
    for(const val of n.values){
      if(typeof val==="string"){
        row.write(val.slice(1),c,3,"hex");
        row[c+3]=255;c+=4;
      }else{row.writeFloatLE(val,p);p+=4;}
    }
    if(n.type==="color")row[27]=Math.round(n.values[1]*255);
    parts.push(row);
    bytes+=32;
    if(n.type==="texture"){
      const fname=file(root,n.image,".rgba");
      const len=fs.statSync(fname).size;
      check(len<=8+2048*2048*4&&(bytes+=len)<=64*1024*1024,"Лимит текстур 64 МиБ");
      const image=fs.readFileSync(fname);
      check(sha(image)===n.image,"Изменилась текстура");
      parts.push(image);
    }
  }
  return Buffer.concat(parts);
}
async function input(req,limit){
  let n=0;
  const chunks=[];
  for await(const b of req){
    check((n+=b.length)<=limit,"Слишком большой запрос");
    chunks.push(b);
  }
  return Buffer.concat(chunks);
}
export function materialApi(root,run){
  let writing=false,rendering=0;
  return async (req,reply)=>{
    const route=req.url.slice("/asset-compiler/materials".length);
    let locked=false,render=false;
    try{
      if(req.method==="GET"){
        if(route)return reply(404);
        const state=library(root);
        return reply(200,{...state,targets:projectTargets(root,state)});
      }
      if(route==="/image"){
        let bytes=await input(req,8+2048*2048*4);
        if(req.headers["content-type"]==="application/json"){
          check(bytes.length<=256);
          const {asset}=JSON.parse(bytes);
          const s=libraryCatalog(root,undefined,{textures:true}).registry.assets.find(a=>a.id===asset&&a.kind==="texture")?.surface;
          check(s&&digest.test(s.digest)&&s.width<=2048&&s.height<=2048,"Сначала подготовьте эту текстуру");
          const raw=readLevels(textureDir(root),s.digest);
          bytes=Buffer.alloc(8+4*s.width*s.height);
          bytes.writeUInt32LE(s.width);bytes.writeUInt32LE(s.height,4);
          check(raw.copy(bytes,8)===bytes.length-8);
        }
        const w=bytes.readUInt32LE(),h=bytes.readUInt32LE(4);
        check(w&&h&&w<=2048&&h<=2048&&bytes.length===8+w*h*4);
        return reply(200,{image:blob(root,bytes,".rgba")});
      }
      if(!["/draft","/preview","/save","/assign","/revert"].includes(route))return reply(404);
      const {revision,id,graph,target,source}=JSON.parse(await input(req,65536));
      const state=library(root);
      if(route!=="/preview"&&route!=="/draft"){
        if(writing||revision!==state.revision)return reply(409,{error:"Библиотека изменилась. Обновите список перед сохранением."});
        writing=locked=true;
      }
      if(route==="/revert"){
        const old=state.materials.find(m=>m.id===id);
        check(old?.source&&source?.id===id&&old.source.hash===source.hash&&old.source.ref===source.ref,"Нет правки этого материала");
        checkSource(root,source);
        state.materials=state.materials.filter(m=>m!==old);
        if(state.selected===id)delete state.selected;
      }else if(route==="/assign"){
        check(typeof target==="string"&&key.test(target),"Выберите грань или слот модели");
        if(id===null)delete state.bindings[target];
        else{
          check(state.materials.some(m=>m.id===id&&!m.source),"Для отдельного назначения создайте копию");
          state.bindings[target]=id;
        }
      }else{
        check(rendering<3,"Дождитесь завершения расчёта");
        rendering++;render=true;
        const w=route==="/save"?graph.size:128;
        const {color,normal,profile}=lower(graph);
        async function bake(nodes){
          const result=await run(root,["--material-map"],encode(root,nodes,w));
          check(result.length===4*w*w);
          return result;
        }
        const pixels=await bake(color);
        const map=normal?await bake(normal):null;
        if(route==="/draft")return reply(200,cacheSample(root,w,pixels,map,profile));
        if(route==="/preview")return reply(200,map?Buffer.concat([pixels,map]):pixels);
        const old=state.materials.find(m=>m.id===id);
        const pin=source?checkSource(root,source):null;
        check(!old?.source||pin&&old.source.hash===pin.hash&&old.source.ref===pin.ref,"Исходный пакет изменился");
        if(pin){
          check(id===pin.id&&graph.sourceId===pin.id&&(!old||old.source),"Материал не совпадает с графом");
        }else check(old||id===null,"Материал не найден");
        check(old||state.materials.length<512,"Лимит библиотеки");
        graph.name=graph.name.trim();
        check(pin||!state.materials.some(m=>!m.source&&m!==old&&m.graph.name.toLowerCase()===graph.name.toLowerCase()),"Такое имя уже занято");
        const hash=blob(root,texture2D([{w,h:w,pixels}]),".ktx2");
        const alpha=pixels.some((v,i)=>i%4===3&&v!==255);
        const detail=map?blob(root,texture2D([{w,h:w,pixels:map}]),".ktx2"):null;
        if(profile?.[26]===-1)profile[26]=alpha?2:0;
        const signature=(digest,fx,n)=>fx?sha(JSON.stringify([digest,fx,n])):digest;
        const key=signature(hash,profile,detail);
        const ref=parseInt(key.slice(0,7),16)+0x10000000;
        check(!state.materials.some(m=>m.ref===ref&&signature(m.digest,m.profile,m.normal)!==key),"Конфликт идентификаторов текстур");
        const entry={id:id??randomUUID(),...(pin?{source:pin}:{}),graph,digest:hash,ref,alpha,...(profile?{profile,normal:detail}:{})};
        if(old)state.materials[state.materials.indexOf(old)]=entry;
        else state.materials.unshift(entry);
        state.selected=entry.id;
      }
      const targets=projectTargets(root,state);
      state.revision++;
      fs.mkdirSync(folder(root),{recursive:true});
      if(!process.env.L2_BSP_PROJECT_DIR&&route!=="/assign"){
        syncTree(root,null,state);
      }else{
        const temp=path.join(folder(root),randomUUID()+".tmp");
        fs.writeFileSync(temp,JSON.stringify(state,null,2),{flag:"wx"});
        fs.renameSync(temp,index(root));
      }
      return reply(200,{...state,targets});
    }catch(err){
      return reply(422,{error:err.code||err instanceof SyntaxError?"Проверьте граф, локальные файлы и сборку импортёра":err.message});
    }finally{
      if(locked)writing=false;
      if(render)rendering--;
    }
  };
}
