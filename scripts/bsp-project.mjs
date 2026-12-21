// Private localhost editor. No request can supply a filesystem path.
import fs from "node:fs";
import path from "node:path";
import {randomUUID,createHash} from "node:crypto";
import {installWalls,loadScene,compileScene,revision,recordOffset} from "../web/bsp-scene.mjs";
import {bspBase} from "./bsp-paths.mjs";
import {bspTargets,library,overrideBsp,sceneImage} from "./material-store.mjs";
import {materials} from "./bsp-materials.mjs";
import {sourceCatalog} from "./world-content.mjs";

const hash=data=>createHash("sha256").update(data).digest("hex");
const read=file=>Uint8Array.from(fs.readFileSync(file)).buffer;

// Edits are durable. Compiled preview cells may be regenerated from the same source.
export function projectPaths(root,override){
  if(override)return {dir:override,cache:path.join(override,"cache"),legacy:override};
  return {
    dir:path.join(root,"content/Maps/17_22/BSP"),
    cache:path.join(root,"target/editor-cache/bsp/17_22"),
    legacy:path.join(root,"data/bsp-project/17_22")
  };
}

function u32(n){
  const b=Buffer.alloc(4);
  b.writeUInt32LE(n);
  return b;
}

// The edited f64 table in cells is the only copy of the positions.
function pack(topology,cells,zones,textures,root,bindings){
  if(hash(zones)!=="eb74c1f5fba99dba8cf5228802f7cd82b1c8548e2b0f8786457a11485a34612f")
    throw Error("Другая версия зон Model400");
  const ids=new Set(),start=recordOffset(cells);
  for(let at=start;at<cells.length;at+=56){
    const draw=cells.readUInt32LE(at+12);
    if(draw>=0x10000000&&draw<0x20000000)ids.add(draw);
    else if([4,6].includes(draw))ids.add(cells.readInt32LE(at+4));
  }
  for(const b of Object.values(bindings)){
    if(b.profile?.[23]>0&&ids.has(b.ref))ids.add(b.ref+0x10000000);
  }
  if(ids.size>256)throw Error("Превышен лимит 256 карт BSP");
  const blob=bytes=>[u32(bytes.length),bytes];
  const parts=[Buffer.from("L2BSP001"),...blob(topology),...blob(cells),...blob(zones),u32(ids.size)];
  for(const id of ids){
    if(id>=0x10000000){
      const bytes=overrideBsp(root,bindings,id)??textures.get(id)?.game();
      if(!bytes)throw Error("Нет назначенного материала");
      parts.push(u32(id),...blob(bytes));continue;
    }
    const image=textures.get(id);
    if(!image)throw Error("Нет текстуры BSP "+id);
    parts.push(u32(id>>>0),...blob(image.game()));
  }
  return Buffer.concat(parts);
}

function install(file,bytes){
  fs.mkdirSync(path.dirname(file),{recursive:true});
  const temp=file+"."+randomUUID()+".tmp";
  fs.writeFileSync(temp,bytes,{flag:"wx"});
  fs.renameSync(temp,file);
}

function compileFiles(mesh,draft,bindings){
  const {header,cells,textured,shown}=compileScene(mesh,draft,{game:true,bindings});
  const files=new Map([["vertices.bin",header]]);
  for(const [cell,records] of cells)files.set(cell+".bin",Buffer.concat(records));
  return {files,textured,shown,chunks:cells.size};
}

export async function openProject(root,override){
  const {dir,cache,legacy}=projectPaths(root,override);
  const activeDir=()=>fs.existsSync(path.join(dir,"current.json"))?dir:legacy;
  const source=bspBase(root);
  const output=override?path.join(override,"runtime/scene.l2b"):path.join(root,"assets/world/regions/17_22/bsp/scene.l2b");
  const indexed=fs.readFileSync(path.join(source,"diagnostic-collision.bci1"));
  const zones=path.join(source,"zones.bzp1");
  const mesh=await loadScene(Uint8Array.from(indexed).buffer,read(path.join(source,"surface-triangles.bscsv")));
  const topology=Buffer.concat([indexed.subarray(0,16),indexed.subarray(16+24*indexed.readUInt32LE(8))]);
  let catalog={},textures=new Map(),graphs={nodes:[],roots:{}},sourceRevision;
  try {
    ({catalog,textures,graphs,revision:sourceRevision}=await materials(root,mesh));
  }catch(err){
    // Model400 wall cutouts must survive a missing texture library.
    console.warn("BSP materials unavailable",err.message);
    catalog=sourceCatalog(root)??{};
  }
  for(const face of mesh.faces){
    const saved=catalog[face.key];
    if(saved)Object.assign(face,saved,{flags:face.flags??saved.flags});
  }
  installWalls(mesh,catalog);
  const current=path.join(dir,"current.json");
  function get(){
    const folder=activeDir(),pointer=path.join(folder,"current.json");
    if(!fs.existsSync(pointer))return {version:null,draft:{base:revision,moves:[]}};
    const {version}=JSON.parse(fs.readFileSync(pointer,"utf8"));
    if(!/^[a-f0-9-]{36}$/.test(version))throw Error("Неверная версия проекта");
    const data=path.join(folder,version);
    const manifest=JSON.parse(fs.readFileSync(path.join(data,"manifest.json"),"utf8"));
    const json=fs.readFileSync(path.join(data,"edits.json"));
    if(hash(json)!==manifest.edits)throw Error("Файл правок повреждён");
    return {version,draft:JSON.parse(json),manifest};
  }
  const scratch=path.join(dir,"draft.json");
  function recover(state=get()){
    const file=fs.existsSync(scratch)?scratch:path.join(activeDir(),"draft.json");
    if(!fs.existsSync(file))return {token:null};
    const bytes=fs.readFileSync(file);
    const data=JSON.parse(bytes);
    return data.version===state.version?{token:hash(bytes),draft:data.draft}:{token:null};
  }
  function autosave({draft,previous,token}){
    const state=get();
    if(state.version!==previous||recover(state).token!==token)
      throw Error("Черновик изменён в другом окне. Загрузите проект.");
    compileScene(mesh,draft);
    const bytes=JSON.stringify({version:previous,draft:{base:revision,moves:draft.moves}});
    fs.mkdirSync(dir,{recursive:true});
    const temp=path.join(dir,randomUUID()+".tmp");
    fs.writeFileSync(temp,bytes,{flag:"wx"});
    fs.renameSync(temp,scratch);
    return {token:hash(bytes)};
  }
  const targets=()=>{
    const values=bspTargets(root,library(root));
    if(Object.values(values).some(v=>textures.has(v.ref)))throw Error("Конфликт ссылок материалов BSP");
    return values;
  };
  function prepare(files,bindings){
    if(!textures.size)throw Error("Проверьте источник материалов BSP");
    return pack(topology,Buffer.concat([...files.values()]),fs.readFileSync(zones),textures,root,bindings);
  }
  function save(draft,previous,token=null){
    if(recover().token!==token)throw Error("Черновик изменён. Загрузите проект.");
    if(previous!==get().version)throw Error("Проект изменился. Загрузите сохранённую версию");
    const bindings=targets();
    const {files:compiled,textured,shown,chunks}=compileFiles(mesh,draft,bindings);
    const ready=fs.existsSync(zones)&&textures.size>0;
    if(!ready&&fs.existsSync(output))throw Error("Проверьте зоны и источник материалов BSP перед сборкой.");
    const game=ready?prepare(compiled,bindings):null;
    const json=JSON.stringify({base:revision,moves:draft.moves});
    const version=randomUUID(),data=path.join(dir,version);
    fs.mkdirSync(data,{recursive:true});
    fs.writeFileSync(path.join(data,"edits.json"),json);
    const files={},folder=path.join(cache,version);
    fs.mkdirSync(folder,{recursive:true});
    for(const [name,bytes] of compiled){
      fs.writeFileSync(path.join(folder,name),bytes,{flag:"wx"});
      files[name]=hash(bytes);
    }
    const manifest={layout:2,sourceRevision,walls:!!mesh.walls,bindings,edits:hash(json),files,shown,textured,chunks,game:game&&hash(game)};
    fs.writeFileSync(path.join(data,"manifest.json"),JSON.stringify(manifest,null,2));
    const temp=path.join(dir,version+".tmp");
    fs.writeFileSync(temp,JSON.stringify({version}));
    if(game)install(output,game);
    fs.renameSync(temp,current);
    return {version,manifest};
  }
  function build(version){
    const state=get();
    if(!version||version!==state.version)throw Error("Сначала сохраните актуальный проект");
    if(sourceRevision&&state.manifest.sourceRevision!==sourceRevision||mesh.walls&&!state.manifest.walls)
      return Buffer.concat([...compileFiles(mesh,state.draft,state.manifest.bindings??{}).files.values()]);
    const {files}=state.manifest;
    const entries=Object.entries(files);
    if(entries[0]?.[0]!=="vertices.bin")throw Error("Нет таблицы вершин");
    const split=state.manifest.layout===2;
    const folder=path.join(split?cache:activeDir(),version);
    let rebuilt;
    const chunks=entries.map(([name,digest])=>{
      if(!/^(vertices|-?\d+_-?\d+)\.bin$/.test(name))throw Error("Неверный чанк");
      const file=path.join(folder,name);
      if(split&&!fs.existsSync(file)){
        if(!rebuilt){
          rebuilt=compileFiles(mesh,state.draft,state.manifest.bindings).files;
          if(rebuilt.size!==entries.length||entries.some(([key,h])=>!rebuilt.has(key)||hash(rebuilt.get(key))!==h))
            throw Error("Исходные данные BSP изменились. Проверьте проект и сохраните новую версию.");
          fs.mkdirSync(folder,{recursive:true});
        }
        fs.writeFileSync(file,rebuilt.get(name),{flag:"wx"});
      }
      const bytes=fs.readFileSync(file);
      if(hash(bytes)!==digest)throw Error("Повреждён чанк "+name);
      return bytes;
    });
    return Buffer.concat(chunks);
  }
  function game(version){
    const state=get();
    if(version!==(state.version??"base"))throw Error("Другая версия BSP");
    const bindings=targets();
    // Never overwrite the saved package when only the editor bindings changed.
    if(state.version&&((sourceRevision&&state.manifest.sourceRevision!==sourceRevision)||(mesh.walls&&!state.manifest.walls)||JSON.stringify(bindings)!==JSON.stringify(state.manifest.bindings??{})))
      return prepare(compileFiles(mesh,state.draft,bindings).files,bindings);
    const digest=state.manifest?.game;
    if(digest&&fs.existsSync(output)){
      const bytes=fs.readFileSync(output);
      if(hash(bytes)===digest)return bytes;
    }
    if(!textures.size)throw Error("Проверьте источник материалов BSP");
    const bytes=state.version?pack(topology,build(version),fs.readFileSync(zones),textures,root,bindings):
      prepare(compileFiles(mesh,state.draft,bindings).files,bindings);
    if(digest&&hash(bytes)!==digest)throw Error("Изменились материалы BSP. Сохраните новую версию.");
    if(!fs.existsSync(output)||!fs.readFileSync(output).equals(bytes))install(output,bytes);
    return bytes;
  }
  function release(){
    if(!textures.size)throw Error("Не удалось собрать материалы BSP из Content");
    const bindings=targets();
    return prepare(compileFiles(mesh,get().draft,bindings).files,bindings);
  }
  async function lightmaps(){
    const {inspectLightmaps}=await import("./bsp-lightmaps.mjs");
    return inspectLightmaps(root,"17_22",{mesh,moves:get().draft.moves});
  }
  return {catalog,textures,graphs,get,save,build,game,release,autosave,recover,lightmaps};
}

export function localBsp(root,port,dir) {
  let project;
  return async (req,res)=>{
    const reply=(status,data,type="application/json; charset=utf-8")=>{
      res.writeHead(status,{"Content-Type":type,"Cache-Control":"no-store"});
      res.end(Buffer.isBuffer(data)?data:JSON.stringify(data));
    };
    const url=new URL(req.url,"http://127.0.0.1");
    const route=url.pathname;
    if(req.method!=="GET"&&!(req.method==="POST"&&["/bsp-project","/bsp-local/draft"].includes(route)&&
       req.headers.origin==="http://127.0.0.1:"+port&&req.headers["content-type"]==="application/json"))
      return reply(403,{});
    try {
      const p=await (project??=openProject(root,dir));
      if(req.method==="POST"){
        let bytes=0;
        const chunks=[];
        for await(const chunk of req){
          if((bytes+=chunk.length)>3*1024*1024)return reply(413,{});
          chunks.push(chunk);
        }
        const data=JSON.parse(Buffer.concat(chunks));
        if(route==="/bsp-local/draft")return reply(200,p.autosave(data));
        return reply(200,p.save(data.draft,data.previous,data.token));
      }
      if(route==="/bsp-project")return reply(200,{...p.get(),recovery:p.recover()});
      if(route==="/bsp-local/lightmaps")return reply(200,await p.lightmaps());
      if(route==="/bsp-local/graphs")return reply(200,p.graphs);
      if(route==="/bsp-local/catalog")return reply(200,p.catalog);
      if(route==="/bsp-local/game")return reply(200,p.game(url.searchParams.get("version")),"application/octet-stream");
      const match=/^\/assets\/bsp-local\/(-?\d+)\.(png|ktx2)$/.exec(route);
      if(match&&match[2]==="ktx2"&&+match[1]>=0x10000000){
        const bytes=overrideBsp(root,bspTargets(root,library(root)),+match[1])??sceneImage(root,+match[1])??p.textures.get(+match[1])?.game();
        return bytes?reply(200,bytes,"image/ktx2"):reply(404,{});
      }
      if(match&&p.textures.has(+match[1])){
        const image=p.textures.get(+match[1]);
        return match[2]==="ktx2"?reply(200,image.game(),"image/ktx2"):reply(200,image.bytes,"image/png");
      }
      return reply(404,{});
    }catch(err){
      console.warn("BSP project",err.message);
      return reply(400,{error:err.code?"Проверьте файлы локального проекта":err.message});
    }
  };
}
