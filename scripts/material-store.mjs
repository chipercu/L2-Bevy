// Local editor only. The browser supplies IDs, never paths or shader text.
import {decodeLevels,levelFile,validSize,firstLevel,textureDir,readInputImage,storeInputImage} from "./texture-levels.mjs";
import fs from "node:fs";
import path from "node:path";
import {randomUUID,createHash} from "node:crypto";
import {lower,timeline,sampleUV} from "../web/material-model.mjs";
import {texture2D,animationArray} from "./terrain-mips.mjs";
import {applyAttributes} from "./material-attributes.mjs";
import {syncTree,treeInfo} from "./content-tree.mjs";
import {sourceCatalog,terrainSlots,validTerrainKey,worldIndex} from "./world-content.mjs";
import {terrainBuild,terrainPacket} from "./terrain-world.mjs";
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
export const editorInput=(root,id)=>readInputImage(folder(root),id);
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
    check((key.test(target)||validTerrainKey(target))&&m&&digest.test(m.digest));
    result[target]={id,digest:m.digest,ref:m.ref,size:m.graph.size,alpha:m.alpha,...(m.maskUV!=null?{maskUV:m.maskUV}:{}),...(m.secondaryUV!=null?{secondaryUV:m.secondaryUV}:{}),...(m.uvChannel?{uvChannel:m.uvChannel}:{}),...(m.layers?{layers:m.layers}:{}),...(m.animation?{animation:m.animation}:{}),...(m.profile?{profile:m.profile,normal:m.normal}:{})};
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
// A Content edit follows every matching source. Explicit assignments
// always win, including when a user later edits the original graph.
export function bspTargets(root,state){
  const edits=new Map(state.materials.filter(m=>m.source).map(m=>[m.id,m.source]));
  const bindings={};
  if(edits.size){
    const catalog=sourceCatalog(root);
    const world=catalog&&worldIndex(root,catalog);
    if(world)for(const [key,f] of Object.entries(catalog)){
      const a=world.names.get(f.name.toLowerCase());
      if(a&&edits.has(a.id)&&matchesSource(a,edits.get(a.id))&&
        ![-118,-93,-261,-129].includes(f.material)&&f.wall?.length!==0)bindings["b:"+key]=a.id;
    }
  }
  for(const [k,id] of Object.entries(state.bindings))if(k.startsWith("b:"))bindings[k]=id;
  return assignments({...state,bindings});
}

export function terrainAssets(root,state=library(root)){
  return terrainBuild(root,assignments(state),id=>overrideImage(root,id));
}
export function liveTerrain(root,slot,ref){
  const targets=assignments(library(root));
  if(slot){
    const draft=drafts.get(ref);
    check(validTerrainKey(slot)&&draft?.root===root,"Обновите предпросмотр слоя");
    targets[slot]=draft.entry;
  }
  return terrainPacket(terrainBuild(root,targets,id=>overrideImage(root,id)??sceneImage(root,id)));
}

function projectTargets(root,state,assets){
  if(!state.materials.some(m=>m.source))return assignments(state);
  const automatic=linkedMaterials(state,assets??libraryCatalog(root).registry?.assets??[]);
  return {...bspTargets(root,state),...assignments({...state,bindings:{...automatic,...state.bindings}})};
}

// Only the material slots actually selected by the model compiler consume
// arrays. Reuse arrays by the ordered KTX2 hashes, independent of playback.
const packed=new Map();
function animateSlots(project,models,clips){
  if(!clips?.length)return;
  const starts=new Map(),members=new Map();
  for(const c of clips)if(c.source?.length){
    starts.set(c.entry,c);
    for(const id of c.frames)members.set(id,members.has(id)?null:c);
  }
  let tree;
  for(const model of models)for(const s of model.game?.surfaces??[]){
    if(!s.texture||model.overrides?.[s.slot])continue;
    const c=starts.get(s.texture)??members.get(s.texture);
    if(!c)continue;
    tree??=new Map(treeInfo(project).rows.map(row=>[row.id,row]));
    if(tree.get(s.texture)?.sha!==s.digest)continue;
    const ids=[...c.frames];
    let loopStart=c.loop?c.loopStart:-1;
    const index=ids.indexOf(s.texture);
    if(index>0&&!starts.has(s.texture)){
      if(loopStart===0)ids.push(...ids.splice(0,index));
      else if(loopStart<0)ids.splice(0,index);
      else continue;
    }
    if(ids.length<2)continue;
    const rows=ids.map(id=>tree.get(id));
    if(rows.some(r=>r?.ext!==".ktx2"||r.format==="G16"||r.width!==rows[0].width||r.height!==rows[0].height)||
       rows[0].width*rows[0].height*rows.length>16777216)continue;
    const key=sha(JSON.stringify([folder(project),rows.map(r=>r.sha)]));
    let digest=packed.get(key);
    if(!digest||!fs.existsSync(file(project,digest,".ktx2"))){
      const layers=rows.map(row=>{
        const data=fs.readFileSync(levelFile(textureDir(project),row));
        check(sha(data)===row.sha,"Изменился кадр анимации");
        return decodeLevels(data,row);
      });
      digest=blob(project,animationArray(layers),".ktx2");
      packed.set(key,digest);
    }
    s.digest=digest;
    s.animation={fps:c.fps,count:ids.length,loopStart};
  }
}
export function withBindings(project,snapshot){
  const state=library(project);
  const models=new Map(snapshot.models.map(m=>[m.assetId,m]));
  for(const [target,binding] of Object.entries(projectTargets(project,state,snapshot.registry?.assets))){
    const [kind,id,slot]=target.split(":");
    const model=models.get(id);
    if(kind==="m"&&model)(model.overrides??={})[slot]=binding;
  }
  animateSlots(project,snapshot.models,state.animations);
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
function compileColor(w,frames){
  const layers=frames.map(pixels=>[{w,h:w,pixels}]);
  return layers.length>1?animationArray(layers):texture2D(layers[0]);
}
function cacheSample(root,w,frames,map,profile,animation,layers,channels){
  const alpha=(layers?frames.slice(0,1):frames).some(pixels=>pixels.some((v,i)=>i%4===3&&v!==255));
  if(profile?.[26]===-1)profile[26]=alpha?2:0;
  const bake=pixels=>texture2D([{w,h:w,pixels}]);
  const color=compileColor(w,frames),detail=map?bake(map):null;
  const digest=sha(color),normal=detail?sha(detail):null;
  const ref=0x10000000+parseInt(sha(JSON.stringify(["sample",digest,normal,profile,animation??layers,channels])).slice(0,7),16);
  const entry={digest,normal,profile,ref,size:w,alpha,animation,layers,...channels};
  drafts.delete(ref);drafts.set(ref,{root,...entry,entry,color,detail});
  if(drafts.size>32)drafts.delete(drafts.keys().next().value);
  return entry;
}
export function overrideImage(root,id){
  let p=file(root,id,".ktx2");
  if(!fs.existsSync(p))p=path.join(root,"content/.registry/mesh-materials",id+".ktx2");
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

const codes=["color","texture","checker","multiply","add","mix","channel","output","subtract","combine","cube","fire"];
export function encodeMap(order,size,frame,readImage){
  const indices=new Map();
  const header=Buffer.alloc(12);
  header.write("MAT1");
  header.writeUInt32LE(size,4);
  header.writeUInt32LE(order.length,8);
  const parts=[header];
  let bytes=12;
  for(const [i,node] of order.entries()){
    const n=node.type==="waveFrames"?{...node,type:"texture",image:node.frames[frame],values:node.uvFrames[frame]}:
      node.type==="sampleUV"?sampleUV(node,frame/node.fps):node.type==="fire"?{...node,values:[node.phase??frame/16,...node.values]}:node.type==="sequence"?{...node,...timeline(node,frame)}:node.type==="animated"?{...node,type:"texture",image:node.frames[frame],values:node.values.slice(0,5)}:node;
    const row=Buffer.alloc(32);
    check(codes.includes(n.type));row[0]=codes.indexOf(n.type);
    row.fill(255,1,4);
    n.inputs.forEach((id,k)=>{if(id!==null)row[k+(n.type==="cube"?24:1)]=indices.get(id);});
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
    if(n.type==="fire"){
      const ramp=n.ramp?Buffer.from(n.ramp,"hex"):Buffer.from(Array.from({length:256},(_,i)=>[Math.min(255,i*3),Math.max(0,2*i-160),Math.max(0,4*i-768),255]).flat().map(v=>Math.min(255,v)));
      check(ramp.length===1024&&(bytes+=1024)<=64*1024*1024,"Проверьте палитру");
      parts.push(ramp);
    }
    if(n.type==="texture"){
      const image=readImage(n.image);
      check((bytes+=image.length)<=64*1024*1024,"Лимит текстур 64 МиБ");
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
function clipRows(root,clip){
  check(Array.isArray(clip.frames)&&clip.frames.length>=2&&clip.frames.length<=256,"Нужно от 2 до 256 кадров");
  const by=new Map(treeInfo(root).rows.map(r=>[r.id,r]));
  const images=clip.frames.map(id=>by.get(id));
  const first=images[0];
  check(images.every(r=>r?.ext===".ktx2"&&r.format!=="G16"&&r.width===first.width&&r.height===first.height),
    "Нужны цветовые текстуры одинаковых размеров");
  check(first.width*first.height*images.length<=16*1024*1024,"Кадры занимают больше 64 МиБ");
  return images;
}

export function materialApi(root,run,lookup){
  let writing=false,rendering=0;
  return async (req,reply)=>{
    const route=req.url.slice("/asset-compiler/materials".length);
    let locked=false,render=false;
    try{
      if(req.method==="GET"){
        if(route)return reply(404);
        const state=library(root);
        return reply(200,{...state,terrainSlots,targets:projectTargets(root,state)});
      }
      if(route==="/image"){
        let bytes=await input(req,8+2048*2048*4);
        if(req.headers["content-type"]==="application/json"){
          check(bytes.length<=256);
          const {asset,animation}=JSON.parse(bytes);
          if(animation){
            const clip=library(root).animations?.find(c=>c.id===animation);
            check(clip,"Анимация не найдена");
            const images=clipRows(root,clip);
            const frames=images.map(row=>{
              const pixels=firstLevel(textureDir(root),row);
              const head=Buffer.alloc(8);head.writeUInt32LE(row.width);head.writeUInt32LE(row.height,4);
              return storeInputImage(folder(root),Buffer.concat([head,pixels]));
            });
            return reply(200,{frames,fps:clip.fps,loop:clip.loop,loopStart:clip.loopStart});
          }
          const row=lookup?.(asset);
          const s=row?.ext===".ktx2"&&row.digest?row:libraryCatalog(root,undefined,{textures:true}).registry.assets.find(a=>a.id===asset&&a.kind==="texture")?.surface;
          check(s?.format!=="G16","Карта G16 не подходит для цветового входа");
          check(s&&digest.test(s.digest)&&validSize(s.width,s.height),"Сначала подготовьте эту текстуру");
          const raw=firstLevel(textureDir(root),s);
          bytes=Buffer.alloc(8+4*s.width*s.height);
          bytes.writeUInt32LE(s.width);bytes.writeUInt32LE(s.height,4);
          check(raw.copy(bytes,8)===bytes.length-8);
        }
        const w=bytes.readUInt32LE(),h=bytes.readUInt32LE(4);
        check(validSize(w,h)&&bytes.length===8+w*h*4);
        return reply(200,{image:storeInputImage(folder(root),bytes)});
      }
      if(!["/draft","/preview","/save","/assign","/revert","/animation"].includes(route))return reply(404);
      const {revision,id,graph,target,source,clip}=JSON.parse(await input(req,262144));
      const state=library(root);
      if(route!=="/preview"&&route!=="/draft"){
        if(writing||revision!==state.revision)return reply(409,{error:"Библиотека изменилась. Обновите список перед сохранением."});
        writing=locked=true;
      }
      if(route==="/animation"){
        check(!process.env.L2_BSP_PROJECT_DIR,"Изменение доступно в основной библиотеке");
        const clips=state.animations??=[];
        const old=clips.find(c=>c.id===id);
        check(old||id===null,"Анимация не найдена");
        const {frames,fps,loop,loopStart,name}=clip;
        check(typeof name==="string"&&name.trim()&&name.length<=70&&
          Number.isFinite(fps)&&fps>=0.01&&fps<=240&&typeof loop==="boolean"&&Number.isInteger(loopStart)&&
          loopStart>=0&&loopStart<frames.length,"Проверьте имя, FPS и начало цикла");
        const entry={...old,schema:1,id:old?.id??"anim-"+randomUUID(),name:name.trim(),entry:old?.entry??frames[0],
          edited:true,frames,fps,loop,loopStart};
        clipRows(root,entry);
        if(old)clips[clips.indexOf(old)]=entry;else clips.push(entry);
        state.revision++;
        syncTree(root,null,state,true);
        return reply(200,{...state,terrainSlots,targets:projectTargets(root,state),clipId:entry.id});
      }
      if(route==="/revert"){
        const old=state.materials.find(m=>m.id===id);
        check(old?.source&&source?.id===id&&old.source.hash===source.hash&&old.source.ref===source.ref,"Нет правки этого материала");
        checkSource(root,source);
        state.materials=state.materials.filter(m=>m!==old);
        for(const [k,v] of Object.entries(state.bindings))if(v===id)delete state.bindings[k];
        if(state.selected===id)delete state.selected;
      }else if(route==="/assign"){
        check(typeof target==="string"&&(key.test(target)||validTerrainKey(target)),"Выберите грань, слой или слот модели");
        if(id===null)delete state.bindings[target];
        else{
          check(state.materials.some(m=>m.id===id&&(!m.source||m.source.id===id)),"Сначала сохраните материал");
          check(!target.startsWith("b:")||![-4,-7,-10,-15,-16,-17].includes(state.materials.find(m=>m.id===id).layers?.[0]),"VertexColor требует модель с цветом вершин");
          state.bindings[target]=id;
        }
      }else{
        check(rendering<3,"Дождитесь завершения расчёта");
        rendering++;render=true;
        const w=route==="/save"?graph.size:128;
        const {color,normal,profile,animation,layers,extra,uvChannel,secondaryUV,maskUV,missingUV}=lower(graph);
        check(!missingUV,"Эта комбинация слоёв с разными UV пока недоступна");
        async function bake(nodes,frame=0){
          const result=await run(root,["--material-map"],encodeMap(nodes,w,frame,id=>readInputImage(folder(root),id)));
          check(result.length===4*w*w);
          return result;
        }
        const count=animation?.count??1;
        check((count+(extra?.length??0))*w*w*4<=64*1024*1024,"Массив больше 64 МиБ. Уменьшите размер материала");
        const map=normal?await bake(normal):null;
        const frames=[];
        for(let i=0;i<count;i++)frames.push(await bake(color,i));
        if(extra)for(const nodes of extra)frames.push(await bake(nodes));
        if(route==="/draft")return reply(200,cacheSample(root,w,frames,map,profile,animation,layers,{uvChannel,secondaryUV,maskUV}));
        if(route==="/preview")return reply(200,Buffer.concat(map?(layers?[...frames,map]:frames.flatMap(f=>[f,map])):frames));
        const old=state.materials.find(m=>m.id===id);
        const pin=source?checkSource(root,source):null;
        check(!old?.source||pin&&old.source.hash===pin.hash&&old.source.ref===pin.ref,"Исходный пакет изменился");
        if(pin){
          check(id===pin.id&&graph.sourceId===pin.id&&(!old||old.source),"Материал не совпадает с графом");
        }else check(old||id===null,"Материал не найден");
        check(old||state.materials.length<512,"Лимит библиотеки");
        graph.name=graph.name.trim();
        check(pin||!state.materials.some(m=>!m.source&&m!==old&&m.graph.name.toLowerCase()===graph.name.toLowerCase()),"Такое имя уже занято");
        check(![-4,-7,-10,-15,-16,-17].includes(layers?.[0])||!Object.entries(state.bindings).some(([k,v])=>k.startsWith("b:")&&v===id),"Сначала отвяжите материал от BSP");
        const hash=blob(root,compileColor(w,frames),".ktx2");
        const alpha=(layers?frames.slice(0,1):frames).some(pixels=>pixels.some((v,i)=>i%4===3&&v!==255));
        const detail=map?blob(root,texture2D([{w,h:w,pixels:map}]),".ktx2"):null;
        if(profile?.[26]===-1)profile[26]=alpha?2:0;
        const signature=(digest,fx,n,clip)=>fx?sha(JSON.stringify(clip?[digest,fx,n,clip]:[digest,fx,n])):digest;
        const key=signature(hash,profile,detail,animation??layers);
        const ref=parseInt(key.slice(0,7),16)+0x10000000;
        check(!state.materials.some(m=>m.ref===ref&&signature(m.digest,m.profile,m.normal,m.animation??m.layers)!==key),"Конфликт идентификаторов текстур");
        const entry={id:id??randomUUID(),...(pin?{source:pin}:{}),graph,digest:hash,ref,alpha,...(maskUV!=null?{maskUV}:{}),...(secondaryUV!=null?{secondaryUV}:{}),...(uvChannel?{uvChannel}:{}),...(layers?{layers}:{}),...(animation?{animation}:{}),...(profile?{profile,normal:detail}:{})};
        if(old)state.materials[state.materials.indexOf(old)]=entry;
        else state.materials.unshift(entry);
        state.selected=entry.id;
      }
      const targets=projectTargets(root,state);
      if(Object.keys(state.bindings).some(validTerrainKey)){
        check(terrainAssets(root,state),"Террейн не импортирован в Content");
      }
      const uv=Object.entries(targets).filter(([,b])=>b.uvChannel||b.secondaryUV!=null||b.maskUV!=null);
      if(uv.length){
        const models=new Map(libraryCatalog(root).models.map(m=>[m.assetId,m]));
        for(const [key,b] of uv){
          const [kind,id]=key.split(":");
          const channel=Math.max(b.uvChannel??0,b.secondaryUV??0,b.maskUV??0);
          check(kind==="m"&&channel<(models.get(id)?.uvSets??1),"Для назначения нужен UV"+channel+" на модели");
        }
      }
      const vertices=Object.entries(targets).filter(([,b])=>[-4,-7,-10,-15,-16,-17].includes(b.layers?.[0]));
      if(vertices.length){
        const revision=treeInfo(root).current;
        const colors=revision?applyAttributes(root,revision,[]):{};
        check(vertices.every(([key])=>key.startsWith("m:")&&colors[key.split(":")[1]]),
          "Для одного из слотов нет цвета вершин. Проверьте импорт USX");
      }
      state.revision++;
      fs.mkdirSync(folder(root),{recursive:true});
      if(!process.env.L2_BSP_PROJECT_DIR&&route!=="/assign"){
        syncTree(root,null,state);
      }else{
        const temp=path.join(folder(root),randomUUID()+".tmp");
        fs.writeFileSync(temp,JSON.stringify(state,null,2),{flag:"wx"});
        fs.renameSync(temp,index(root));
      }
      return reply(200,{...state,terrainSlots,targets});
    }catch(err){
      return reply(422,{error:err.code||err instanceof SyntaxError?"Проверьте граф, локальные файлы и сборку импортёра":err.message});
    }finally{
      if(locked)writing=false;
      if(render)rendering--;
    }
  };
}
