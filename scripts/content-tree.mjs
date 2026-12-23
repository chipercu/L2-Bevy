import {createHash} from "node:crypto";
import {spawnSync} from "node:child_process";
import {firstLevel,levelFile,validSize} from "./texture-levels.mjs";
import {fileURLToPath} from "node:url";
// Human-readable working files for the active editor revision. Keep archived
// blobs isolated from external edits. Never accept an absolute path from HTTP.
import path from "node:path";
import fs from "node:fs";

const sha=b=>createHash("sha256").update(b).digest("hex");
const hash=/^[0-9a-f]{64}$/;

function check(ok,msg="Некорректная запись Content"){if(!ok)throw Error(msg);}
const stat=p=>fs.lstatSync(p,{throwIfNoEntry:false});
function directory(base,parts,allowMissing){
  for(const p of [base,...parts.map((_,i)=>path.join(base,...parts.slice(0,i+1)))]){
    if(allowMissing&&!stat(p))continue;
    check(stat(p)?.isDirectory(),"Проверьте папку проекта. Ссылки запрещены.");
  }
  return path.join(base,...parts);
}
function index(base){
  const file=path.join(base,".registry/tree.json");
  if(!stat(file))return {rows:[],generation:null};
  check(stat(file).isFile());
  const doc=JSON.parse(fs.readFileSync(file));
  check(doc.schema===1&&Array.isArray(doc.rows)&&typeof doc.generation==="string");
  return doc;
}
export function treeInfo(root){
  return index(path.join(root,"content"));
}
export function syncTree(root,change=null,pending=null,animationsOnly=false,initial=false){
  const request={layoutRequest:true,change,pending,animationsOnly,initial};
  if(registry(root,["--sync-content"],Buffer.from(JSON.stringify(request)))!=="empty")return treeInfo(root);
}

// Local game paths carry the KTX2 hash. Resolve them without publishing
// another copy in assets/textures during import.
export function textureReader(root,tree){
  const images=new Map(tree.rows.filter(r=>r.ext===".ktx2").map(r=>[r.sha,r]));
  return id=>{
    const row=images.get(id);
    if(!row)return;
    const file=levelFile(directory(path.join(root,"content"),[".registry","textures"]),row);
    check(stat(file)?.isFile());
    const bytes=fs.readFileSync(file);
    check(sha(bytes)===id,"Изменился KTX2");
    return bytes;
  };
}

export function texturePixels(root,row){
  check([".ktx2",".rgba",".rgba.zst"].includes(row?.ext)&&hash.test(row.digest));
  const {width:w,height:h}=row;
  check(validSize(w,h));
  const dir=directory(path.join(root,"content"),[".registry","textures"]);
  const pixels=firstLevel(dir,row);
  check(pixels.length>=w*h*4);
  return pixels.subarray(0,w*h*4);
}

const json=value=>Buffer.from(JSON.stringify(value));
const digest=hash;
export const meshFolder=root=>path.join(root,"content/.registry/meshes");
const pointer=root=>path.join(root,"content/.registry/registry.json");
export function materialFile(root,op,input,id="-"){
  return rawRegistry(root,["--material-file",op,id],input);
}
export const colors=(root,id)=>materialFile(root,"colors",undefined,id);
export function applyAttributes(root,revision,assets){
  const [meshes,updated]=JSON.parse(materialFile(root,"attributes",JSON.stringify(assets),revision));
  updated.forEach((a,i)=>Object.assign(assets[i],a));
  return meshes??{};
}
export function registry(root,args,input){
  return rawRegistry(root,args,input).toString().trim();
}
function rawRegistry(root,args,input){
  const exe=fileURLToPath(new URL("../.local/editor-tools/asset-index.exe",import.meta.url));
  const result=spawnSync(exe,args,{cwd:root,input,windowsHide:true,maxBuffer:512*1024*1024});
  if(result.error)throw result.error;
  if(result.status!==0)throw Error(result.stderr.toString()||"Ошибка реестра Content");
  return result.stdout;
}

export function history(root){
  if(!fs.existsSync(pointer(root))&&!fs.existsSync(path.join(root,"content/registry.json")))return null;
  return JSON.parse(registry(root,["--asset-history"]));
}


export function contentView(root,revision,mode){
  check(digest.test(revision),"Нет такой версии");
  return JSON.parse(registry(root,["--read-assets",mode,revision]));
}

export function snapshot(root,revision){
  return contentView(root,revision,"snapshot");
}

export function publish(root,assets,imports,outputs,previous){
  const header=json([previous,Object.fromEntries(outputs)]);
  const doc=json({schema:1,assets,imports});
  const current=registry(root,["--publish-assets"],Buffer.concat([header,Buffer.from("\n"),doc]));
  check(digest.test(current),"Пересоберите asset-index.exe");
  return current;
}

// Replace one import as a unit. Other collections retain their working
// records and generated files. Shared IDs have one owner and many readers.
export function publishCollection(root,name,records,report,outputs=new Map()){
  const request=json([history(root)?.current,name,Object.fromEntries(outputs),records,report]);
  const current=registry(root,["--publish-collection"],request);
  check(digest.test(current),"Пересоберите asset-index.exe");
  return current;
}


export function libraryCatalog(root,revision,{textures=false}={}){
  return JSON.parse(registry(root,["--read-assets",textures?"editor-textures":"editor-models",revision??"current"]));
}

export function meshInputs(root,revision){
  const [{assets},outputs]=contentView(root,revision,"mesh-inputs");
  const files=new Map(outputs.map(a=>[a.id,a]));
  return {byId:new Map(assets.map(a=>[a.id,a])),files};
}

export function placementFile(root){
  return path.join(root,"content/Maps/placements.json");
}

export function placementSnapshot(workspace,scene=false){
  const {current:revision,models}=libraryCatalog(workspace);
  const input={revision,scene,models:models.map(({assetId,vertices,triangles,game,uvSets})=>
    ({assetId,vertices,triangles,game,...(uvSets?{uvSets}:{})}))};
  return JSON.parse(registry(workspace,["--world-snapshot"],Buffer.from(JSON.stringify(input))));
}
