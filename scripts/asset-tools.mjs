import path from "node:path";
// Private editor operations. Only the Rust server handles HTTP.
import {once} from "node:events";
import {openProject} from "./bsp-project.mjs";
import {library,liveTerrain,terrainAssets,overrideBsp,bspTargets} from "./material-store.mjs";
import {clientRoot} from "./client-sources.mjs";
import {existsSync} from "node:fs";

const project=process.cwd(),dir=process.env.L2_BSP_PROJECT_DIR;
if(["registry.json","world/regions/17_22/bsp","material-editor","meshes"].some(n=>existsSync(path.join(project,"content",n))))
  throw Error("Старая структура Content. Закройте редактор и выполните node scripts/migrate-content.mjs");
console.log=console.error;
let inventory,bsp;
const reply=(status,data={})=>({status,data});
const ok=data=>reply(200,data);

async function execute({op,args},bytes){
  switch(op){
    case "invalidate":
      inventory=null;
      return reply(204);
    case "source": inventory=null;return ok({});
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
        const data=args.path?terrainAssets(project)?.get(args.path):liveTerrain(project,args.slot,Number(args.draft),args.sample&&{entry:args.sample,color:bytes.subarray(0,args.split),detail:bytes.subarray(args.split),root:project});
        return data?ok(data):reply(204);
      }catch(e){return reply(422,Buffer.from(e.code?"Content":e.message));}
    }
  }
  try{
    const p=await (bsp??=openProject(project,dir));
    switch(op){
      case "draft": return ok(p.autosave(args));
      case "save": return ok(p.save(args.draft,args.previous,args.token));
      case "lightmaps": return ok(await p.lightmaps());
      case "graphs": return ok(p.graphs);
      case "bspCatalog": return ok(p.catalog);
      case "game":return ok(p.game(args));
      case "png":case "ktx2":{
        const image=p.textures.get(args);
        const data=op==="png"?image?.bytes:
          (args>=0x10000000?(overrideBsp(project,bspTargets(project,library(project)),args)):null)??image?.game();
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
