import {exportTemp} from "./export-temp.mjs";
import {applyAttributes} from "./material-attributes.mjs";
import {createHash,randomUUID} from "node:crypto";
import {spawn,spawnSync} from "node:child_process";
import {firstLevel,levelFile,readLevels,validSize} from "./texture-levels.mjs";
import {fileURLToPath} from "node:url";
import {bindingBatch} from "./mesh-surfaces.mjs";
// Human-readable working files for the active editor revision. Keep archived
// blobs isolated from external edits. Never accept an absolute path from HTTP.
import path from "node:path";
import fs from "node:fs";

const sha=b=>createHash("sha256").update(b).digest("hex");
const hash=/^[0-9a-f]{64}$/;
const layout="by-kind-v1";
const roots=["StaticMeshes","Textures","SysTextures","Materials","Objects"];
function check(ok,msg="Некорректная запись Content"){if(!ok)throw Error(msg);}
const stat=p=>fs.lstatSync(p,{throwIfNoEntry:false});
const device=/^(con|prn|aux|nul|com[1-9¹²³]|lpt[1-9¹²³])(\.|$)/i;
const invalid=/[<>:"/\\|?*\x00-\x1f]/g;
function safe(s){
  return typeof s==="string"&&s.length>0&&s.length<=100&&s.trim()===s&&
    !s.startsWith(".")&&!s.endsWith(".")&&!device.test(s)&&s.replace(invalid,"")===s;
}
function clean(s){
  const v=s.replace(invalid,"_").trim().replace(/^[. ]+|[. ]+$/g,"");
  return safe(v)?v:"_"+(v.slice(0,74).trimEnd().replace(/\.+$/,"")||"Object")+"_"+sha(s).slice(0,8);
}
export function location(dir,name){
  const parts=typeof dir==="string"?dir.split("/"):[];
  check(roots.includes(parts[0])&&parts.length<=12&&parts.every(safe)&&safe(name)&&
    dir.length+name.length<=190,"Проверьте имя и папку внутри "+roots.join(", "));
  return dir+"/"+name;
}
function directory(base,parts,create){
  for(const p of [base,...parts.map((_,i)=>path.join(base,...parts.slice(0,i+1)))]){
    if(create&&!stat(p))fs.mkdirSync(p);
    check(stat(p)?.isDirectory(),"Проверьте папку проекта. Ссылки запрещены.");
  }
  return path.join(base,...parts);
}
function target(base,row,create=false){
  location(row.dir,row.name);
  check([".anim.json",".material.json",".texture.json",".object.json",".glb",".ktx2",".rgba",".rgba.zst"].includes(row.ext));
  return path.join(directory(base,row.dir.split("/"),create),row.name+row.ext);
}

function folderFor(a){
  switch(a.kind){
    case "mesh":return "StaticMeshes";
    case "texture":return "Textures";
    case "material":return "Materials";
    default:return "Objects";
  }
}

function describe(base,a,primary){
  if(a.graph)return {dir:"Materials",name:clean(a.graph.name),ext:".material.json"};
  const file=a.file??"",parts=(a.path||a.id).split(".");
  let name=clean(parts.pop());
  const pack=clean(file.split("/").at(-1).replace(/\.[^.]+$/,"")||parts[0]||"Shared");
  const folder=folderFor(a);
  // UTX and USX may contain distinct exports with the same qualified name.
  // Keep the usual name for the native package, independent of asset order.
  if(primary.has(a.kind+":"+a.path?.toLowerCase())){
    if(a.kind==="mesh"&&/\.utx$/i.test(file))name=clean(name+" (UTX)");
    if(a.kind==="texture"&&/\.usx$/i.test(file))name=clean(name+" (USX)");
  }
  const dir=[folder,pack,...parts.slice(1).map(clean)].join("/");
  const id=a.kind==="mesh"?a.working?.digest:a.kind==="texture"?a.surface?.digest:null;
  if(!id)return {dir,name,ext:a.kind==="material"?".material.json":a.kind==="texture"?".texture.json":".object.json"};
  check(hash.test(id));
  const mesh=a.kind==="mesh",store=directory(base,[".registry",mesh?"meshes":"textures"]);
  if(!mesh){
    const source=levelFile(store,a.surface);
    if(stat(source)?.isFile())return {dir,name,ext:".ktx2",source,id};
  }
  const ext=mesh?".glb":stat(path.join(store,id+".rgba"))?".rgba":".rgba.zst";
  const source=path.join(store,id+ext);
  check(stat(source)?.isFile(),"Нет файла для "+a.path);
  return {dir,name,ext,source,id};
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
  const base=path.join(root,"content");
  if(!stat(path.join(base,".registry")))return treeInfo(root);
  const db=directory(base,[".registry"]),tree=index(base);
  const pointer=path.join(db,"registry.json"),editor=path.join(db,"material-editor");
  const current=stat(pointer)?.isFile()?JSON.parse(fs.readFileSync(pointer)).current:null;
  let revision=0;
  if(stat(editor)){
    const file=path.join(directory(base,[".registry","material-editor"]),"library.json");
    if(stat(file)?.isFile())revision=JSON.parse(fs.readFileSync(file)).revision;
  }
  if(tree.layout===layout&&tree.generation&&tree.current===current&&tree.materials===revision)return tree;
  return syncTree(root)??treeInfo(root);
}
export function treeInfo(root){
  return index(path.join(root,"content"));
}
const logical=r=>(r.dir+"/"+r.name+r.ext).normalize().toLowerCase();
function verify(p,row){
  check(stat(p)?.isFile()&&sha(fs.readFileSync(p))===row.sha,
    "Файл изменён вне редактора. Сохраните его отдельно и верните исходную версию · "+row.dir+"/"+row.name+row.ext);
}
export function reveal(root,id,generation){
  const base=path.join(root,"content"),doc=index(base);
  const row=doc.rows.find(r=>r.id===id);
  check(row&&generation===doc.generation,"Обновите каталог");
  directory(base,[".registry"]);
  const p=target(base,row);
  verify(p,row);
  check(process.platform==="win32"&&process.env.SystemRoot,"Проводник доступен в Windows");
  const exe=path.join(process.env.SystemRoot,"explorer.exe");
  check(stat(exe)?.isFile());
  return new Promise((resolve,reject)=>{
    const child=spawn(exe,["/select,",p],{shell:false,stdio:"ignore",windowsHide:false});
    child.once("error",reject);
    child.once("spawn",()=>{child.unref();resolve();});
  });
}

// Preserve AssetId, original object path, slots and source identity. File
// operations use the previous manifest as the ownership and integrity check.
export function syncTree(root,change=null,pending=null,animationsOnly=false){
  const base=path.join(root,"content"),db=path.join(base,".registry");
  if(!stat(db)){
    check(!change,"Обновите каталог");
    return;
  }
  directory(base,[".registry"]);
  const read=(file,fallback)=>{
    if(!stat(file))return fallback;
    check(stat(file).isFile());
    return JSON.parse(fs.readFileSync(file));
  };
  const current=read(path.join(db,"registry.json"),{})?.current??null;
  if(stat(path.join(db,"material-editor")))directory(base,[".registry","material-editor"]);
  const custom=pending??read(path.join(db,"material-editor/library.json"),{revision:0,materials:[]});
  const old=index(base),prev=new Map(old.rows.map(r=>[r.id,r]));
  if(change){
    check(change.generation===old.generation&&old.current===current&&old.materials===custom.revision&&
      prev.has(change.id),"Каталог изменился. Обновите список.");
    location(change.dir,change.name);
  }
  // A clip edit cannot change any existing texture, material or model.
  if(animationsOnly)check(pending&&!change&&old.current===current&&old.materials===pending.revision-1,
    "Сначала обновите каталог Content");
  let assets=[];
  if(current&&!animationsOnly){
    check(hash.test(current));
    directory(base,[".registry","versions"]);
    assets=snapshot(root,current).assets;
    applyAttributes(root,current,assets);
  }
  const primary=new Set(assets.filter(a=>a.kind==="mesh"&&/\.usx$/i.test(a.file)||
    a.kind==="texture"&&/\.utx$/i.test(a.file)).map(a=>a.kind+":"+a.path?.toLowerCase()));
  const used=new Set(),rows=[],changes=[],remove=[];
  const edits=new Map(custom.materials.filter(m=>m.source).map(m=>[m.id,m]));
  if(animationsOnly)for(const r of old.rows)if(r.ext!==".anim.json"){rows.push(r);used.add(logical(r));}
  const entries=animationsOnly?[]:[...assets,...custom.materials.filter(m=>!m.source)].sort((a,b)=>a.id.localeCompare(b.id));
  const clips=custom.animations??[];
  const ids=new Set([...rows,...entries,...clips].map(a=>a.id));
  check(ids.size===entries.length+rows.length+clips.length);
  const locations=new Map();
  if(animationsOnly)for(const r of rows)locations.set(r.id,r);
  entries.push(...clips);
  for(const a of entries){
    const before=prev.get(a.id);
    const anchor=a.frames&&locations.get(a.entry);
    const d=a.frames?{dir:anchor?.dir??"Textures",name:clean(a.name),ext:".anim.json"}:describe(base,a,primary);
    const override=change?.id===a.id?{dir:change.dir,name:change.name}:before?.override;
    const row={id:a.id,dir:override?.dir??d.dir,name:override?.name??d.name,ext:d.ext};
    if(override)row.override=override;
    if(a.kind==="texture")locations.set(a.id,row);
    if(!override&&used.has(logical(row))&&change&&!a.frames)throw Error("Имя занято в этой папке");
    if(used.has(logical(row))&&!override)row.name=clean(row.name.slice(0,68)+"_"+a.id.slice(0,16));
    check(!used.has(logical(row)),"Имя занято в этой папке");
    used.add(logical(row));
    const file=target(base,row,true);
    const edit=edits.get(a.id);
    const record=edit&&a.kind==="material"&&edit.source.hash===a.packageHash&&edit.source.ref===a.ref?{...a,edit}:a;
    const data=d.source?null:Buffer.from(JSON.stringify(record,null,2)+"\n");
    row.sha=data?sha(data):d.id===before?.digest&&before.ext===row.ext?before.sha:null;
    if(d.source)row.digest=d.id;
    if(d.source&&a.kind==="texture"){row.width=a.surface.width;row.height=a.surface.height;row.levels=a.surface.levels??1;}
    if(a.surface?.format==="G16")row.format="G16";
    if(row.ext===".ktx2"&&(before?.format!==row.format||before?.width!==row.width||before?.height!==row.height||before?.levels!==row.levels))row.sha=null;
    const same=before&&logical(row)===logical(before);
    if(same&&row.sha===before.sha&&row.name===before.name&&row.dir===before.dir&&stat(file)?.isFile()){
      rows.push(row);continue;
    }
    if(!same)check(!stat(file),"В папке уже есть файл "+row.name+row.ext);
    if(before){
      const from=target(base,before,true);
      if(stat(from)){
        verify(from,before);
        remove.push(from);
        if(!same&&row.sha===before.sha){
          // A pure move can reuse the verified working file. Never link to
          // immutable registry blobs. Keep rollback copies until publication.
          rows.push(row);
          changes.push({row,file,move:remove.length-1});
          continue;
        }
      }
    }
    if(d.source){
      const bytes=fs.readFileSync(d.source);
      row.sha=sha(bytes);
      if(d.ext===".glb")check(row.sha===d.id);
      else readLevels(path.dirname(d.source),row);
    }
    rows.push(row);
    changes.push({row,file,data,source:d.source});
  }
  for(const row of old.rows)if(!ids.has(row.id)){
    const file=target(base,row,true);
    if(stat(file)){verify(file,row);remove.push(file);}
  }
  if(old.layout===layout&&!pending&&!change&&!changes.length&&!remove.length&&old.current===current&&old.materials===custom.revision)return old;
  const doc={schema:1,layout:animationsOnly?old.layout:layout,current,materials:custom.revision,generation:randomUUID(),rows};
  const job=exportTemp(root,"tree"),stage=job.dir,saved=[],added=[];
  try{
    for(const [i,c] of changes.entries()){
      if(c.move!==undefined)continue;
      const temp=path.join(stage,"new"+i);
      if(c.source)fs.copyFileSync(c.source,temp,fs.constants.COPYFILE_FICLONE);
      else fs.writeFileSync(temp,c.data,{flag:"wx"});
      verify(temp,c.row);
    }
    const manifest=path.join(stage,"next.json");
    fs.writeFileSync(manifest,JSON.stringify(doc),{flag:"wx"});
    check(index(base).generation===old.generation,"Каталог изменился. Обновите список.");
    for(const [i,p] of remove.entries()){
      const backup=path.join(stage,"old"+i);
      fs.renameSync(p,backup);saved.push([backup,p]);
    }
    for(const [i,c] of changes.entries()){
      const flags=fs.constants.COPYFILE_EXCL|fs.constants.COPYFILE_FICLONE;
      if(c.move===undefined)fs.copyFileSync(path.join(stage,"new"+i),c.file,flags);
      else{
        const backup=saved[c.move][0];
        try{fs.linkSync(backup,c.file);}
        catch(e){
          if(!["EPERM","ENOSYS","ENOTSUP","EOPNOTSUPP","EXDEV"].includes(e.code))throw e;
          fs.copyFileSync(backup,c.file,flags);
        }
      }
      added.push(c.file);
    }
    if(pending){
      const file=path.join(directory(base,[".registry","material-editor"],true),"library.json");
      const next=path.join(stage,"materials.json"),backup=path.join(stage,"previous.json");
      fs.writeFileSync(next,JSON.stringify(pending,null,2),{flag:"wx"});
      if(stat(file)){
        check(stat(file).isFile());
        fs.copyFileSync(file,backup);
        saved.push([backup,file]);
      }else added.push(file);
      fs.renameSync(next,file);
    }
    fs.renameSync(manifest,path.join(db,"tree.json"));
  }catch(e){
    for(const p of added)fs.unlinkSync(p);
    for(const [backup,p] of saved)fs.renameSync(backup,p);
    job.close();
    throw e;
  }
  job.close();
  return doc;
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

export function restoreManifest(root,assets,outputs,expected){
  const graph=assets.map(({id,kind,path,links,dependencies})=>({id,kind,path,links,dependencies}));
  const build=registry(root,["--restore-asset-manifest",expected],json([graph,Object.fromEntries(outputs)]));
  check(build===expected);
  return build;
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
