// Offline test and publication adapters for the native BSP commands.
import {fileURLToPath} from "node:url";
import {spawnSync} from "node:child_process";
import fs from "node:fs";
import path from "node:path";
import {prepareBsp,replayInput} from "./world-content.mjs";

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

const exe=fileURLToPath(new URL("../.local/editor-tools/asset-index.exe",import.meta.url));
function native(mode,input,options={}){
  const result=spawnSync(exe,[mode],{...options,input,windowsHide:true,maxBuffer:256*1024*1024});
  if(result.error)throw result.error;
  if(result.status!==0)throw Error(result.stderr.toString().trim()||"Ошибка компилятора BSP");
  return result.stdout;
}

export function compileFiles(mesh,draft,bindings={},expected){
  if(draft?.base!==mesh.base)throw Error("Файл от другой версии BSP");
  const faces=mesh.faces.map(({key,kind,vertices,material,flags,retired,program,defaultBinding,size,axes,origin})=>
    ({key,kind,vertices,material,flags,retired,program,defaultBinding,size,axes,origin}));
  const input={expected,...replayInput(mesh,draft.moves),faces,bindings,walls:!!mesh.walls};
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

export function command(root,op,args,override){
  const env={...process.env};
  if(override)env.L2_BSP_PROJECT_DIR=path.resolve(override);
  else delete env.L2_BSP_PROJECT_DIR;
  return native("--bsp-command",Buffer.from(JSON.stringify({op,args})),{cwd:root,env});
}

export async function openProject(root,override){
  const run=(op,args)=>command(root,op,args,override);
  const json=(op,args)=>JSON.parse(run(op,args));
  const {catalog,graphs,textures}=json("inspect");
  const state=flag=>JSON.parse(native(flag,Buffer.alloc(0),{cwd:root,
    env:{...process.env,L2_BSP_PROJECT_DIR:override?path.resolve(override):""}}));
  return {catalog,graphs,textures:new Map(Object.entries(textures).map(([id,t])=>[Number(id),t])),
    get:()=>state("--bsp-state"),recover:()=>state("--bsp-recover").recovery,
    autosave:args=>json("draft",args),
    save:(draft,previous,token=null)=>json("save",{draft,previous,token}),
    game:id=>run("game",id),release:()=>run("release"),build:id=>run("build",id),
    lightmaps:()=>json("lightmaps")};
}
export const projectChart=(chart,p)=>prepareBsp("project",{chart,p});
export const containsTriangle=(node,poly,points)=>prepareBsp("contains",{p:node.p,poly,points});
