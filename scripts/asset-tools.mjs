import {colors} from "./material-attributes.mjs";
import {initialTree,textureReader,syncTree,treeInfo,reveal,swatch,texturePixels} from "./content-tree.mjs";
import {materialApi} from "./material-store.mjs";
import {withMeshMaterials} from "./mesh-materials.mjs";
import {placementSnapshot} from "./content-tree.mjs";
import {scanPackage,packageName} from "../tools/l2-world-extractor/materials/package-tables.mjs";
import {clientFile,clientRoot} from "./client-sources.mjs";
// Mounted only by the loopback editor. No standalone listener or HTML shell.
import {createHash} from "node:crypto";
import {promisify} from "node:util";
import {execFile} from "node:child_process";
import fs from "node:fs/promises";
import path from "node:path";
import {libraryCatalog} from "./content-tree.mjs";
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

export function assetCompiler(project,onExport=()=>{}){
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
  async function sources(){
    return (await index()).map(line=>{
      const [kind,bytes,name]=line.split("\t");
      return {kind,name,bytes:Number(bytes)};
    });
  }

  let inspecting=false;
  async function inspect(req,reply){
    if(inspecting)return reply(409,{error:"Дождитесь завершения чтения пакета"});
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
        try{return reply(200,await withMeshMaterials(project,placementSnapshot(project,true)));}
        catch{return reply(409,{error:"Обновите размещения в редакторе"});}
      }
      const catalog=/^\/asset-compiler\/catalog\.json(?:\?revision=([a-f0-9]{64}))?$/.exec(req.url);
      if(catalog){
        try{
          const doc=libraryCatalog(project,catalog[1],{textures:!catalog[1]});
          return reply(200,doc.current===doc.revision?await withMeshMaterials(project,doc):doc);
        }
        catch{return reply(catalog[1]?404:503,{error:"Проверьте реестр или пересоберите модели"});}
      }
      return reply(404);
    }
    if(req.method!=="POST")return reply(405);
    if(req.url==="/asset-compiler/content"){
      const input=await readInput(req,reply);
      if(!input)return;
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
    if(req.url.startsWith("/asset-compiler/materials/"))return materials(req,(status,data)=>{
      if(status===200&&["/asset-compiler/materials/save","/asset-compiler/materials/revert","/asset-compiler/materials/animation"].includes(req.url)&&!process.env.L2_BSP_PROJECT_DIR){
        tree=treeInfo(project);
        tiles=new Map(tree.rows.map(r=>[r.id,r]));
        problem=null;
      }
      return reply(status,data);
    });
    if(req.url==="/asset-compiler/tables"||req.url==="/asset-compiler/preview")return inspect(req,reply);
    // Private callbacks from Rust. Public routes are allowlisted in api.rs.
    if(req.url==="/asset-compiler/internal/source"){
      onExport();
      return reply(200);
    }
    if(req.url==="/asset-compiler/internal/sync"||req.url==="/asset-compiler/internal/reload"){
      updateTree(req.url.endsWith("/reload"));
      onExport();
      return reply(problem?409:200);
    }
    return reply(404);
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
