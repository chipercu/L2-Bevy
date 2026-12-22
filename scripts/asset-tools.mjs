import {colors} from "./material-attributes.mjs";
import {initialTree,textureReader,syncTree,treeInfo,reveal,swatch,texturePixels} from "./content-tree.mjs";
import {materialApi} from "./material-store.mjs";
import {withMeshMaterials} from "./mesh-materials.mjs";
import {placementSnapshot,sceneModels} from "./mesh-placements.mjs";
import {scanPackage,packageName} from "../tools/l2-world-extractor/materials/package-tables.mjs";
import {clientFile,clientRoot} from "./client-sources.mjs";
// Mounted only by the loopback editor. No standalone listener or HTML shell.
import {createHash,randomBytes} from "node:crypto";
import {promisify} from "node:util";
import {spawn,execFile} from "node:child_process";
import fs from "node:fs/promises";
import path from "node:path";
import {libraryCatalog} from "./content-tree.mjs";
import {glbFolder} from "./content-tree.mjs";
import {resolveStatic} from "./static-security.mjs";


// The index receives a package buffer, never a path supplied by the browser.
async function runIndex(project,args,bytes){
  const exe=path.join(project,".local","editor-tools","asset-index.exe");
  const pending=promisify(execFile)(exe,args,
    {cwd:project,windowsHide:true,timeout:20000,encoding:"buffer",maxBuffer:args[0]==="--preview"?72*1024*1024:33*1024*1024});
  pending.child.stdin.on("error",()=>{}); // A rejected input can close stdin early. execFile reports the exit status.
  pending.child.stdin.end(bytes);
  return (await pending).stdout;
}

export async function nativeTables(project,name,bytes,lookup=[]){
  return JSON.parse(await runIndex(project,["--tables",packageName(name),...lookup],bytes));
}

export function nativePreview(project,name,bytes,ref,level){
  return runIndex(project,["--preview",packageName(name),String(ref),String(level)],bytes);
}

export function assetCompiler(project,port,onExport=()=>{}){
  let tree,tiles,problem;
  function updateTree(startup=false){
    try{
      // An isolated test project may read the published catalog, but starting
      // it must never launch a migration in the owner's working directory.
      if(startup&&process.env.L2_BSP_PROJECT_DIR)tree=treeInfo(project);
      else tree=startup?initialTree(project):syncTree(project)??treeInfo(project);
      tiles=new Map(tree.rows.map(r=>[r.id,r]));
      problem=null;
    }catch(e){problem=e.code||e.message;console.warn("Content:",problem);}
  }
  updateTree(true);
  const token=randomBytes(32).toString("hex");
  const origin="http://127.0.0.1:"+port;
  let task={state:"idle",log:"",exit:null};
  let child=null;
  let plannedSource,plan,trialReport;
  let scan;
  let changing=false;
  async function index(args=[]){
    const exe=path.join(project,".local","editor-tools","asset-index.exe");
    const {stdout}=await promisify(execFile)(exe,args,{cwd:project,windowsHide:true,timeout:15000,maxBuffer:4*1024*1024});
    return stdout.split(/\r?\n/).filter(Boolean);
  }
  async function readInput(req,reply){
    const reject=status=>{reply(status);return null;};
    if(!/^application\/json(?:;|$)/i.test(req.headers["content-type"]??""))return reject(415);
    let input;
    try{
      const parts=[];
      let total=0;
      for await(const chunk of req){
        if((total+=chunk.length)>16384)return reject(413);
        parts.push(chunk);
      }
      input=JSON.parse(Buffer.concat(parts).toString("utf8"));
      if(!input||Array.isArray(input)||typeof input!=="object")return reject(400);
    }catch{return reject(400);}
    return input;
  }
  async function settings(req,reply){
    if(changing)return reply(409,{error:"Дождитесь окончания переключения"});
    const input=await readInput(req,reply);
    if(!input)return;
    if(!Object.hasOwn(input,"path"))return reply(200,{paths:await index(["--roots"])});
    if(changing||child||inspecting)return reply(409,{error:"Дождитесь завершения текущей операции"});
    const name=typeof input.path==="string"?input.path.trim():"";
    if(!name||/[\x00-\x1f]/.test(name))return reply(400,{error:"Укажите путь к папке клиента"});
    changing=true;
    try{
      const paths=await index([input.remove===true?"--remove-root":"--set-root",name]);
      catalogId=randomBytes(16).toString("hex");
      scan=undefined;
      plan=trialReport=plannedSource=undefined;
      if(["plan","trial"].includes(task.kind))task={state:"idle",log:"",exit:null};
      onExport();
      return reply(200,{paths});
    }catch{
      return reply(422,{error:"Проверьте путь. Нужна локальная папка клиента с пакетами в Maps, StaticMeshes, Textures или других папках ресурсов."});
    }finally{changing=false;}
  }
  async function sources(){
    return (await index()).map(line=>{
      const [kind,bytes,name]=line.split("\t");
      return {kind,name,bytes:Number(bytes)};
    });
  }

  let inspecting=false;
  let catalogId=randomBytes(16).toString("hex");
  async function inspect(req,reply){
    if(inspecting||changing)return reply(409,{error:"Дождитесь завершения чтения пакета"});
    if(req.headers["x-l2-catalog"]!==catalogId)return reply(409,{error:"Источник изменился. Обновите список файлов."});
    const preview=req.url==="/asset-compiler/preview";
    inspecting=true;
    try{
      const input=await readInput(req,reply);
      if(!input)return;
      const {file,lookup=[],ref,level=0}=input;
      if(preview&&(!Number.isInteger(ref)||ref<1||ref>1000000||
        !Number.isInteger(level)||level<0||level>15))return reply(400);
      if(typeof file!=="string"||!/\.(usx|utx|unr|ukx|uax|u)$/i.test(file)||
         !Array.isArray(lookup)||![0,2].includes(lookup.length)||
         lookup.some(s=>typeof s!=="string"||!s||s.length>2048||s.includes("\0")))return reply(400);
      const root=handle.activeRoot();
      const entry=(await sources()).find(s=>s.name===file);
      if(!root||!entry)return reply(404,{error:"Пакет отсутствует в выбранном клиенте"});
      const p=clientFile(file,root);
      if(!p)return reply(404);
      const meta=await fs.lstat(p);
      if(!meta.isFile()||meta.size>256*1024*1024)return reply(413,{error:"Для просмотра нужен обычный файл до 256 МиБ"});
      const source=await fs.readFile(p);
      if(preview&&input.digest!==undefined&&createHash("sha256").update(source).digest("hex")!==input.digest)
        return reply(409,{error:"Пакет изменился. Повторите импорт."});
      if(preview&&input.graph===true){
        if(!Number.isInteger(input.time)||input.time<0||input.time>60000||
          !/^[a-f0-9]{64}$/.test(input.digest??""))return reply(400);
        const sample=await scanPackage(source,file,{tableReader:bytes=>runIndex(project,
          ["--graph-preview",packageName(file),String(ref),String(input.time)],bytes)});
        if(handle.activeRoot()!==root)return reply(409,{error:"Обновите список файлов"});
        return reply(200,sample);
      }
      const result=await scanPackage(source,file,{tableReader:bytes=>preview?
        nativePreview(project,file,bytes,ref,level):nativeTables(project,file,bytes,lookup)});
      if(handle.activeRoot()!==root)return reply(409,{error:"Обновите список файлов"});
      return reply(200,result);
    }catch(e){
      if(e.code==="ENOENT")return reply(503,{error:"Пересоберите каталог через L2 - Run Client"});
      if(preview)return reply(422,{error:"Предпросмотр недоступен. Проверьте формат, размер и уровень текстуры или свойства материала."});
      return reply(422,{error:"Не удалось прочитать пакет. Проверьте версию, таблицы и границы объектов."});
    }finally{inspecting=false;}
  }
  function start(kind,source,selection){
    const mesh=kind!=="terrain";
    const options=kind==="rebuild"?["--rebuild"]:selection??[];
    const native=kind==="glb";
    const args=native?["--import-usx"]:kind==="attributes"?["scripts/material-attributes.mjs",selection[1]]:kind==="animations"?["scripts/texture-animations.mjs",selection[1]]:kind==="trial"?["scripts/import-trial.mjs",...selection]:kind==="plan"?["scripts/plan-import.mjs"]:mesh?["scripts/asset-batch.mjs",...options]:
      ["-NoProfile","-ExecutionPolicy","Bypass","-File","scripts/prepare-chunks.ps1"];
    const command=native?path.join(project,".local/editor-tools/asset-index.exe"):mesh?process.execPath:"powershell.exe";
    const reporting=kind==="plan"||kind==="trial";
    const job=spawn(command,args,{stdio:reporting?["ignore","pipe","pipe","ipc"]:"pipe",cwd:project,windowsHide:true,shell:false,env:{...process.env,L2_EDITOR_IMPORT_ROOT:source??""}});
    if(kind!=="trial")plan=undefined;
    trialReport=undefined;
    plannedSource=reporting?source:undefined;
    if(reporting){
      job.once("message",doc=>{
        if(kind==="plan")plan=doc;
        else trialReport=doc;
      });
      if(kind==="trial")job.send(plan,err=>{if(err)job.kill();});
    }
    task={kind,state:"running",log:"",exit:null};
    child=job;
    const append=data=>{task.log=(task.log+data).slice(-65536);};
    for(const stream of [job.stdout,job.stderr])stream.setEncoding("utf8").on("data",append);
    job.on("error",err=>append(err.message));
    job.on("close",code=>{
      task.exit=code;
      task.state=code===0?"done":mesh&&code===2?"partial":"failed";
      if(mesh&&!["plan","trial"].includes(kind)){
        updateTree(["textures","animations"].includes(kind)&&code===0);
        if(problem){append("\nContent · "+problem);task.state="partial";}
        onExport();
      }
      child=null;
    });
  }
  const materials=materialApi(project,runIndex,id=>tiles?.get(id));

  const handle=async (req,res)=>{
    const reply=(status,body={})=>{
      if(Buffer.isBuffer(body)){
        res.writeHead(status,{"Content-Type":"application/octet-stream","Cache-Control":"no-store"});
        return res.end(body);
      }
      res.writeHead(status,{"Content-Type":"application/json","Cache-Control":"no-store"});
      res.end(JSON.stringify(body));
    };
    if(req.headers.host!=="127.0.0.1:"+port||
       (req.headers.origin!==undefined&&req.headers.origin!==origin)||
       (req.headers["sec-fetch-site"]&&req.headers["sec-fetch-site"]!=="same-origin"))
      return reply(403);
    if(req.method==="GET"){
      if(req.url==="/asset-compiler/content.json")return reply(problem?409:200,problem?{error:problem}:tree);
      const attribute=/^\/asset-compiler\/colors\/([a-f0-9]{64})$/.exec(req.url);
      if(attribute){try{return reply(200,colors(project,attribute[1]));}catch{return reply(404);}}
      const image=/^\/asset-compiler\/texture\/([a-f0-9]{16})\/([a-f0-9]{64})$/.exec(req.url);
      if(image){
        const row=tiles?.get(image[1]);
        if(row?.digest!==image[2])return reply(409);
        try{return reply(200,texturePixels(project,row));}
        catch{return reply(404);}
      }
      const thumb=/^\/asset-compiler\/swatch\/([a-f0-9]{16})$/.exec(req.url);
      if(thumb){
        try{return reply(200,swatch(project,tiles.get(thumb[1])));}
        catch{return reply(404);}
      }
      if(req.url==="/asset-compiler/materials")return materials(req,reply);
      if(req.url==="/asset-compiler/placements.json"){
        try{return reply(200,await withMeshMaterials(project,sceneModels(placementSnapshot(project))));}
        catch{return reply(409,{error:"Обновите размещения в редакторе"});}
      }
      if(req.url==="/asset-compiler/plan-report"){
        if(!["plan","trial"].includes(task.kind)||!["done","partial"].includes(task.state)||changing)return reply(404);
        if(!plan||task.kind==="trial"&&!trialReport)return reply(404);
        if(plannedSource!==handle.activeRoot())return reply(409);
        return reply(200,trialReport?{...plan,trial:trialReport}:plan);
      }
      if(req.url==="/asset-compiler/status")return reply(200,{...task,token});
      if(req.url==="/asset-compiler/sources"){
        try{
          res.setHeader("X-L2-Catalog",catalogId);
          scan??=sources().finally(()=>{scan=null;});
          return reply(200,await scan);
        }catch{return reply(503,{error:"Запустите L2 - Run Client для сборки каталога Rust"});}
      }
      const catalog=/^\/asset-compiler\/catalog\.json(?:\?revision=([a-f0-9]{64}))?$/.exec(req.url);
      if(catalog){
        try{
          const doc=libraryCatalog(project,catalog[1],{textures:!catalog[1]});
          return reply(200,doc.current===doc.revision?await withMeshMaterials(project,doc):doc);
        }
        catch{return reply(catalog[1]?404:503,{error:"Проверьте реестр или пересоберите модели"});}
      }
      const base=glbFolder(project);
      const name=/^\/asset-compiler\/([a-f0-9]{64}\.glb)$/.exec(req.url)?.[1];
      if(!name)return reply(404);
      try{
        const file=await resolveStatic({base,file:path.join(base,name)});
        if(!file)return reply(403);
        const bytes=await fs.readFile(file);
        res.writeHead(200,{"Content-Type":"model/gltf-binary","Cache-Control":"no-store"});
        res.end(bytes);
      }catch(err){
        return reply(404);
      }
      return;
    }
    if(req.method!=="POST")return reply(405);
    if(req.headers.origin!==origin||req.headers["x-l2-token"]!==token)return reply(403);
    if(req.url==="/asset-compiler/content"){
      const input=await readInput(req,reply);
      if(!input)return;
      if(child||changing)return reply(409,{error:"Дождитесь завершения импорта"});
      try{
        if(input.action==="show")await reveal(project,input.id,input.generation);
        else if(input.action==="move"){
          tree=syncTree(project,input);
          tiles=new Map(tree.rows.map(r=>[r.id,r]));
          problem=null;
        }else if(input.action==="refresh")updateTree();
        else return reply(400);
        return reply(problem?409:200,problem?{error:problem}:tree);
      }catch(e){return reply(409,{error:e.code||e.message});}
    }
    if(child&&req.url.startsWith("/asset-compiler/materials/"))return reply(409,{error:"Дождитесь завершения импорта"});
    if(req.url.startsWith("/asset-compiler/materials/"))return materials(req,(status,data)=>{
      if(status===200&&["/asset-compiler/materials/save","/asset-compiler/materials/revert","/asset-compiler/materials/animation"].includes(req.url)&&!process.env.L2_BSP_PROJECT_DIR){
        tree=treeInfo(project);
        tiles=new Map(tree.rows.map(r=>[r.id,r]));
        problem=null;
      }
      return reply(status,data);
    });
    if(req.url==="/asset-compiler/tables"||req.url==="/asset-compiler/preview")return inspect(req,reply);
    if(req.url==="/asset-compiler/source-root"){
      try{return await settings(req,reply);}
      catch{return reply(503,{error:"Не удалось прочитать параметры источника. Проверьте сборку каталога Rust."});}
    }
    const kind=/^\/asset-compiler\/(terrain|glb|rebuild|surfaces|batch|textures|animations|attributes|placements|plan|trial)$/.exec(req.url)?.[1];
    if(!kind)return reply(404);
    if(child||changing)return reply(409);
    let source;
    if(["glb","surfaces","batch","textures","animations","attributes","placements","plan","trial"].includes(kind)){
      try{source=handle.activeRoot();}catch{return reply(503);}
      if(!source)return reply(422,{error:"Выберите источник в настройках редактора"});
      if(req.headers["x-l2-source"]!==encodeURIComponent(source))
        return reply(409,{error:"Источник изменился. Проверьте папку перед экспортом."});
    }
    let selection;
    if(kind==="trial"){
      const ids=req.headers["x-l2-selection"]??"";
      if(typeof ids!=="string"||ids&&!/^[a-f0-9]{64}(,[a-f0-9]{64}){0,15}$/.test(ids))
        return reply(400,{error:"Выберите не более 16 пакетов USX"});
      selection=ids?ids.split(","):[];
      if(selection.length!==new Set(selection).size)return reply(400,{error:"Повтор пакета"});
      if(!plan||plannedSource!==source||!["done","partial"].includes(task.state))
        return reply(409,{error:"Повторите расчёт для активного источника"});
    }else if(kind==="attributes"||kind==="animations"||kind==="batch"||kind==="textures"||kind==="placements"){
      const revision=req.headers["x-l2-revision"];
      if(!/^[a-f0-9]{64}$/.test(revision))return reply(400,{error:"Выберите текущую версию библиотеки"});
      selection=["--"+kind,revision];
    }else if(kind==="surfaces"){
      const id=req.headers["x-l2-mesh"],revision=req.headers["x-l2-revision"];
      if(!/^[a-f0-9]{16}$/.test(id)||!/^[a-f0-9]{64}$/.test(revision))return reply(400,{error:"Выберите модель текущей версии"});
      selection=["--surfaces",revision,id];
    }
    start(kind,source,selection);
    reply(202,task);
  };
  let indexed,readTexture;
  handle.texture=id=>{
    if(!tree||problem)return;
    if(indexed!==tree){readTexture=textureReader(project,tree);indexed=tree;}
    return readTexture(id);
  };
  handle.activeRoot=()=>clientRoot(project);
  return handle;
}
