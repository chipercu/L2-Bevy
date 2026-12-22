import {applyAttributes} from "./material-attributes.mjs";
import {createHash} from "node:crypto";
import {spawnSync} from "node:child_process";
import {firstLevel,levelFile,validSize} from "./texture-levels.mjs";
import {fileURLToPath} from "node:url";
import {materialOp} from "./texture-levels.mjs";
// A null reference is distinct from an unresolved nonzero import.
export const unassigned=link=>link?.status==="null"&&link.ref===0&&link.targetId==null;
// Batch descriptors so a large catalog uses one native request per 4096 slots.
export function bindingBatch(byId,files){
  const rows=[],destinations=[];
  function flush(){
    if(!rows.length)return;
    const values=materialOp("catalogBindings",rows);
    check(values.length===rows.length,"Неполный каталог материалов");
    destinations.forEach(([target,index],i)=>target[index]=values[i]);
    rows.length=destinations.length=0;
  }
  function add(target,mesh,slot){
    const link=mesh.links[slot];
    destinations.push([target,target.length]);
    target.push(null);
    if(unassigned(link))rows.push({slot,empty:true});
    else{
      const id=link.targetId,resource=byId.get(id),shader=resource.kind==="material";
      const {texture:source,type,mode,outputBlending,hasAlpha}=resource.surface;
      const texture=shader?source:id,file=files.get(texture);
      check(file?.kind==="texture","Нет сборки текстуры");
      const ir=!shader&&hasAlpha?{direct:resource.ir?.direct,
        tags:resource.ir?.tags?.filter(t=>["bMasked","bAlphaTexture","AlphaRef"].includes(t.name))}:undefined;
      rows.push({slot,id,texture,digest:file.sha256,shader,type,mode,outputBlending,
        material:shader?files.get(id)?.sha256:undefined,alpha:hasAlpha,ir});
    }
    if(rows.length===4096)flush();
  }
  return {add,flush};
}

// Human-readable working files for the active editor revision. Keep archived
// blobs isolated from external edits. Never accept an absolute path from HTTP.
import path from "node:path";
import fs from "node:fs";

const sha=b=>createHash("sha256").update(b).digest("hex");
const hash=/^[0-9a-f]{64}$/;

const roots=["StaticMeshes","Textures","SysTextures","Materials","Objects"];
function check(ok,msg="Некорректная запись Content"){if(!ok)throw Error(msg);}
const stat=p=>fs.lstatSync(p,{throwIfNoEntry:false});
const device=/^(con|prn|aux|nul|com[1-9¹²³]|lpt[1-9¹²³])(\.|$)/i;
const invalid=/[<>:"/\\|?*\x00-\x1f]/g;
function safe(s){
  return typeof s==="string"&&s.length>0&&s.length<=100&&s.trim()===s&&
    !s.startsWith(".")&&!s.endsWith(".")&&!device.test(s)&&s.replace(invalid,"")===s;
}
export function location(dir,name){
  const parts=typeof dir==="string"?dir.split("/"):[];
  check(roots.includes(parts[0])&&parts.length<=12&&parts.every(safe)&&safe(name)&&
    dir.length+name.length<=190,"Проверьте имя и папку внутри "+roots.join(", "));
  return dir+"/"+name;
}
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
// Matching manifests have already been synchronized. A manual refresh still
// checks the filesystem and restores missing files.
export function initialTree(root){
  return syncTree(root,null,null,false,true)??treeInfo(root);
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
export function swatch(root,row){
  const pixels=texturePixels(root,row);
  const {width:w,height:h}=row;
  const image=Buffer.alloc(64*64*4);
  for(let y=0;y<64;y++)for(let x=0;x<64;x++)
    image.writeUInt32LE(pixels.readUInt32LE((Math.floor(y*h/64)*w+Math.floor(x*w/64))*4),(y*64+x)*4);
  return image;
}

const json=value=>Buffer.from(JSON.stringify(value));
const digest=hash;
export const meshFolder=root=>path.join(root,"content/.registry/meshes");
const pointer=root=>path.join(root,"content/.registry/registry.json");
export function registry(root,args,input){
  const exe=fileURLToPath(new URL("../.local/editor-tools/asset-index.exe",import.meta.url));
  const result=spawnSync(exe,args,{cwd:root,input,windowsHide:true,maxBuffer:512*1024*1024});
  if(result.error)throw result.error;
  if(result.status!==0)throw Error(result.stderr.toString()||"Ошибка реестра Content");
  return result.stdout.toString().trim();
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
  const index=history(root);
  if(!index){
    if(revision)throw Error("Нет такой версии");
    return {schema:1,models:[]};
  }
  revision??=index.current;
  const [assets,models,outputs,report,issues]=contentView(root,revision,"catalog");
  const colors=applyAttributes(root,revision,assets);
  const files=new Map(outputs.map(a=>[a.id,a]));
  const byId=new Map(assets.map(a=>[a.id,a]));
  const batch=bindingBatch(byId,files);
  for(const model of models){
    const {assetId:id,game}=model,mesh=byId.get(id);
    if(mesh.billboard===true)(game??model).billboard=true;
    if(!game)continue;
    if(colors[id])game.colors=colors[id];
    if(mesh.surface){
      game.surfaces=[];
      for(const slot of mesh.surface.slots)batch.add(game.surfaces,mesh,slot);
    }
  }
  batch.flush();
  return {schema:1,models,...report,registry:{schema:1,issues,assets:assets.map(({working,surface,...a})=>textures&&a.kind==="texture"&&surface?{...a,surface}:a)},
    revision,current:index.current,versions:index.versions};
}


export function worldSources(root,revision){
  check(digest.test(revision));
  return snapshot(root,revision).assets;
}

export function meshInputs(root,revision){
  const [{assets},outputs]=contentView(root,revision,"inputs");
  const files=new Map(outputs.map(a=>[a.id,a]));
  applyAttributes(root,revision,assets);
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
