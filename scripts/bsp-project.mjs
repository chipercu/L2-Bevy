// Private localhost editor. No request can supply a filesystem path.
import fs from "node:fs";
import path from "node:path";
import {randomUUID} from "node:crypto";
import {installWalls,revision} from "../web/bsp-scene.mjs";

import {bspTargets,library,overrideBsp} from "./material-store.mjs";
import {materials} from "./bsp-materials.mjs";
import {sourceCatalog} from "./world-content.mjs";

export function bspBase(root){
  const base=path.join(root,"content/Maps/17_22/BSP/base");
  return fs.existsSync(base)?base:path.join(root,"assets/world/bsp/visual-preview");
}



// Edits are durable. Compiled preview cells may be regenerated from the same source.
export function projectPaths(root,override){
  if(override)return {dir:override,legacy:override};
  return {
    dir:path.join(root,"content/Maps/17_22/BSP"),
    legacy:path.join(root,"data/bsp-project/17_22")
  };
}

function u32(n){
  const b=Buffer.alloc(4);
  b.writeUInt32LE(n);
  return b;
}

import {fileURLToPath} from "node:url";
import {spawnSync} from "node:child_process";


const exe=fileURLToPath(new URL("../.local/editor-tools/asset-index.exe",import.meta.url));
function native(mode,input,options={}){
  const result=spawnSync(exe,[mode],{...options,input,windowsHide:true,maxBuffer:256*1024*1024});
  if(result.error)throw result.error;
  if(result.status!==0)throw Error(result.stderr.toString().trim()||"Ошибка компилятора BSP");
  return result.stdout;
}

function pack(topology,cells,zones,textures,root,bindings){
  const normals=Object.values(bindings).filter(b=>b.profile?.[23]>0).map(b=>b.ref);
  const blob=bytes=>[u32(bytes.length),bytes];
  const prefix=Buffer.concat([...blob(Buffer.from(JSON.stringify(normals))),...blob(cells)]);
  const ids=JSON.parse(native("--bsp-images",prefix));
  const parts=[prefix,...blob(topology),...blob(zones)];
  for(const id of ids){
    const bytes=(id>=0x10000000?overrideBsp(root,bindings,id):null)??textures.get(id)?.game();
    if(!bytes)throw Error(id>=0x10000000?"Нет назначенного материала":"Нет текстуры BSP "+id);
    parts.push(...blob(bytes));
  }
  return native("--bsp-pack",Buffer.concat(parts));
}

export function compileFiles(mesh,draft,bindings={},expected){
  if(draft?.base!==mesh.base)throw Error("Файл от другой версии BSP");
  const moves=draft.moves;
  if(!Array.isArray(moves)||moves.length>512||JSON.stringify(moves).length>2*1024*1024)throw Error("Превышен лимит правок");
  const rotation=moves.map(row=>row?.[5]==="rotate"?row.slice(2,5).map(v=>{
    const r=v*Math.PI/180;
    return [Math.sin(r),Math.cos(r)];
  }):null);
  const faces=mesh.faces.map(({key,kind,vertices,material,flags,retired,program,defaultBinding,size,axes,origin})=>
    ({key,kind,vertices,material,flags,retired,program,defaultBinding,size,axes,origin}));
  const input={expected,source:mesh.points,moves,rotation,faces,bindings,walls:!!mesh.walls};
  const output=native("--bsp-compile",Buffer.from(JSON.stringify(input)));
  if(expected!==undefined)return output;
  let cursor=0;
  function next(){
    const length=output.readUInt32LE(cursor);
    cursor+=4;
    if(length>output.length-cursor)throw Error("Неполный ответ компилятора BSP");
    cursor+=length;
    return output.subarray(cursor-length,cursor);
  }
  const {names,hashes,shown,textured}=JSON.parse(next());
  const files=new Map(names.map(name=>[name,next()]));
  if(cursor!==output.length||files.size!==names.length)throw Error("Ошибка списка ячеек BSP");
  return {files,hashes,shown,textured,chunks:files.size-1};
}

export async function openProject(root,override){
  const source=bspBase(root);
  const output=override?path.join(override,"runtime/scene.l2b"):path.join(root,"assets/world/regions/17_22/bsp/scene.l2b");
  const indexed=fs.readFileSync(path.join(source,"diagnostic-collision.bci1"));
  const zones=path.join(source,"zones.bzp1");
  const mesh=JSON.parse(native("--bsp-source",Buffer.concat([u32(indexed.length),indexed,fs.readFileSync(path.join(source,"surface-triangles.bscsv"))])));
  mesh.polygons=new Map();
  mesh.brushes=new Map();
  mesh.faces.forEach(({brush,key},i)=>{
    for(const [map,id] of [[mesh.brushes,brush],[mesh.polygons,key]]){
      if(!map.has(id))map.set(id,[]);
      map.get(id).push(i);
    }
  });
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
  const options={cwd:root,env:{...process.env,L2_BSP_PROJECT_DIR:override?path.resolve(override):""}};
  const get=()=>JSON.parse(native("--bsp-state",Buffer.alloc(0),options));
  const recover=()=>JSON.parse(native("--bsp-recover",Buffer.alloc(0),options)).recovery;
  function commit(draft,previous,token,manifest,game){
    const edits=JSON.stringify({base:revision,moves:draft.moves});
    const header=Buffer.from(JSON.stringify({id:randomUUID(),edits,previous,token,manifest,autosave:!manifest}));
    return JSON.parse(native("--bsp-commit",Buffer.concat([u32(header.length),header,game??Buffer.alloc(0)]),options));
  }
  function autosave({draft,previous,token}){
    compileFiles(mesh,draft);
    return commit(draft,previous,token);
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
    const {files:compiled,hashes:files,textured,shown,chunks}=compileFiles(mesh,draft,bindings);
    const ready=fs.existsSync(zones)&&textures.size>0;
    if(!ready&&fs.existsSync(output))throw Error("Проверьте зоны и источник материалов BSP перед сборкой.");
    const game=ready?prepare(compiled,bindings):null;
    return commit(draft,previous,token,{layout:2,sourceRevision,walls:!!mesh.walls,bindings,files,shown,textured,chunks},game);
  }
  function build(version){
    const state=get();
    if(!version||version!==state.version)throw Error("Сначала сохраните актуальный проект");
    if(sourceRevision&&state.manifest.sourceRevision!==sourceRevision||mesh.walls&&!state.manifest.walls)
      return Buffer.concat([...compileFiles(mesh,state.draft,state.manifest.bindings??{}).files.values()]);
    if(state.manifest.layout===2){
      if(!state.manifest.files)throw Error("Нет таблицы вершин");
      return compileFiles(mesh,state.draft,state.manifest.bindings,state.manifest.files);
    }
    return native("--bsp-legacy",Buffer.from(version),options);
  }
  function runtime(version,bytes=Buffer.alloc(0)){
    const header=Buffer.from(JSON.stringify({version,id:randomUUID()}));
    return native("--bsp-runtime",Buffer.concat([u32(header.length),header,bytes]),options);
  }
  function game(version){
    const state=get();
    if(version!==(state.version??"base"))throw Error("Другая версия BSP");
    const bindings=targets();
    // Never overwrite the saved package when only the editor bindings changed.
    if(state.version&&((sourceRevision&&state.manifest.sourceRevision!==sourceRevision)||(mesh.walls&&!state.manifest.walls)||JSON.stringify(bindings)!==JSON.stringify(state.manifest.bindings??{})))
      return prepare(compileFiles(mesh,state.draft,bindings).files,bindings);
    if(state.manifest?.game){
      const cached=runtime(state.version);
      if(cached.length)return cached;
    }
    if(!textures.size)throw Error("Проверьте источник материалов BSP");
    const bytes=state.version?pack(topology,build(version),fs.readFileSync(zones),textures,root,bindings):
      prepare(compileFiles(mesh,state.draft,bindings).files,bindings);
    runtime(state.version,bytes);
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

if(process.argv[2]==="--build-scene"&&process.argv[1]&&
    (await import("node:url")).pathToFileURL(process.argv[1]).href===import.meta.url){
  const {exportFile}=await import("./export-temp.mjs");
  const root=process.cwd(),scene=(await openProject(root)).release();
  const file=path.join(root,"assets/world/regions/17_22/bsp/scene.l2b");
  fs.mkdirSync(path.dirname(file),{recursive:true});
  exportFile(root,file,scene);
  console.log("BSP",scene.length,"bytes");
}
