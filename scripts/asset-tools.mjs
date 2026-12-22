import {initialTree,textureReader,syncTree,treeInfo,reveal,swatch,texturePixels} from "./content-tree.mjs";
import {materialApi} from "./material-store.mjs";
import {withMeshMaterials} from "./mesh-materials.mjs";
import {placementSnapshot} from "./content-tree.mjs";
import {promisify} from "node:util";
import {execFile} from "node:child_process";
import path from "node:path";
import {libraryCatalog} from "./content-tree.mjs";
// The index receives a package buffer, never a path supplied by the browser.
async function runIndex(project,args,bytes){
  const exe=path.join(project,".local","editor-tools","asset-index.exe");
  const pending=promisify(execFile)(exe,args,
    {cwd:project,windowsHide:true,timeout:20000,encoding:"buffer",maxBuffer:33*1024*1024});
  pending.child.stdin.on("error",()=>{}); // A rejected input can close stdin early. execFile reports the exit status.
  pending.child.stdin.end(bytes);
  return (await pending).stdout;
}

// Private editor operations. Only the Rust server handles HTTP.
import {once} from "node:events";
import {openProject} from "./bsp-project.mjs";
import {library,liveTerrain,terrainAssets,overrideImage,sceneImage,overrideBsp,bspTargets} from "./material-store.mjs";
import {clientRoot} from "./client-sources.mjs";
import {existsSync} from "node:fs";

const project=process.cwd(),dir=process.env.L2_BSP_PROJECT_DIR;
if(["registry.json","world/regions/17_22/bsp","material-editor","meshes"].some(n=>existsSync(path.join(project,"content",n))))
  throw Error("Старая структура Content. Закройте редактор и выполните node scripts/migrate-content.mjs");
console.log=console.error;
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
let inventory,bsp,indexed,readTexture;
const materials=materialApi(project,runIndex,id=>tiles?.get(id));
const reply=(status,data={})=>({status,data});
const ok=data=>reply(200,data);

async function execute({op,args},bytes){
  switch(op){
    case "sync":case "reload":
      updateTree(op==="reload");
      inventory=null;
      return reply(problem?409:200);
    case "source": inventory=null;return ok({});
    case "content":
      return reply(problem?409:200,problem?{error:problem}:tree);
    case "refresh":case "show":case "move":
      try{
        if(op==="show")await reveal(project,args.id,args.generation);
        if(op==="move"){
          tree=syncTree(project,args);
          tiles=new Map(tree.rows.map(r=>[r.id,r]));
          problem=null;
        }
        if(op==="refresh")updateTree();
        return reply(problem?409:200,problem?{error:problem}:tree);
      }catch(e){return reply(409,{error:e.code||e.message});}
    case "texture":{
      const row=tiles?.get(args[0]);
      if(row?.digest!==args[1])return reply(409);
      try{return ok(texturePixels(project,row));}catch{return reply(404);}
    }
    case "swatch":
      try{return ok(swatch(project,tiles.get(args)));}catch{return reply(404);}
    case "placements":
      try{return ok(await withMeshMaterials(project,placementSnapshot(project,true)));}
      catch{return reply(409,{error:"Обновите размещения в редакторе"});}
    case "catalog":
      try{
        const doc=libraryCatalog(project,args??undefined,{textures:!args});
        return ok(doc.current===doc.revision?await withMeshMaterials(project,doc):doc);
      }catch{return reply(args?404:503,{error:"Проверьте реестр или пересоберите модели"});}
    case "materials":
      return materials({action:args.action,json:args.json,bytes},(status,data)=>{
        if(status===200&&["save","revert","animation"].includes(args.action)&&!dir){
          tree=treeInfo(project);
          tiles=new Map(tree.rows.map(r=>[r.id,r]));
          problem=null;
        }
        return reply(status,data);
      });
    case "inventory":{
      try{
        const source=clientRoot(project);
        if(!inventory||inventory.source!==source){
          const {loadInventory,inspectorData}=await import("../tools/l2-world-extractor/static-mesh.mjs");
          inventory={source,bytes:Buffer.from(JSON.stringify(inspectorData(loadInventory(project,null,source))))};
        }
        return ok(inventory.bytes);
      }catch{return reply(422,Buffer.alloc(0));}
    }
    case "terrain":{
      try{
        const data=args.path?terrainAssets(project)?.get(args.path):liveTerrain(project,args.slot,Number(args.draft));
        return data?ok(data):reply(204);
      }catch(e){return reply(422,Buffer.from(e.code?"Content":e.message));}
    }
    case "image":{
      let data=overrideImage(project,args)??sceneImage(project,args);
      if(!data&&tree&&!problem){
        if(indexed!==tree){readTexture=textureReader(project,tree);indexed=tree;}
        data=readTexture(args);
      }
      return data?ok(data):reply(204);
    }

  }
  try{
    const p=await (bsp??=openProject(project,dir));
    switch(op){
      case "draft": return ok(p.autosave(args));
      case "save": return ok(p.save(args.draft,args.previous,args.token));
      case "project": return ok({...p.get(),recovery:p.recover()});
      case "lightmaps": return ok(await p.lightmaps());
      case "graphs": return ok(p.graphs);
      case "bspCatalog": return ok(p.catalog);
      case "game":return ok(p.game(args));
      case "png":case "ktx2":{
        const image=p.textures.get(args);
        const data=op==="png"?image?.bytes:
          (args>=0x10000000?(overrideBsp(project,bspTargets(project,library(project)),args)??sceneImage(project,args)):null)??image?.game();
        return data?ok(data):reply(404);
      }
    }
    return reply(404);
  }catch(e){return reply(400,{error:e.code?"Проверьте файлы локального проекта":e.message});}
}

// One operation at a time preserves the revision checks of synchronous stores.
const source=process.stdin[Symbol.asyncIterator]();
let rest=Buffer.alloc(0);
async function read(size){
  const result=Buffer.allocUnsafe(size);
  for(let n=0;n<size;){
    if(!rest.length){
      const {done,value}=await source.next();
      if(done)process.exit(0);
      rest=value;
    }
    const count=rest.copy(result,n);
    rest=rest.subarray(count);
    n+=count;
  }
  return result;
}
async function write(bytes){
  if(!process.stdout.write(bytes))await once(process.stdout,"drain");
}
await write(Buffer.from("L2OP"));
while(true){
  const size=(await read(4)).readUInt32LE();
  if(size>32*1024*1024)throw Error("Invalid operation");
  const header=JSON.parse(await read(size));
  if(header.length>17*1024*1024)throw Error("Invalid payload");
  const input=await read(header.length);
  let status=500,data;
  try{
    const response=await execute(header,input);
    data=response.data instanceof Uint8Array?response.data:Buffer.from(JSON.stringify(response.data));
    status=response.status;
  }catch(e){console.error(e.message);data=Buffer.from("{}");}
  const prefix=Buffer.alloc(8);
  prefix.writeUInt32LE(status);
  prefix.writeUInt32LE(data.length,4);
  await write(prefix);
  await write(data);
}
