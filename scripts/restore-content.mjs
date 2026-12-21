// Recreate generated game assets from the current Content revision. Run offline.
import fs from "node:fs";
import path from "node:path";
import {execFileSync} from "node:child_process";
import {createHash} from "node:crypto";
import {fileURLToPath,pathToFileURL} from "node:url";
import {exportFile} from "./export-temp.mjs";
import {restoreLibrary} from "./asset-library.mjs";
import {placementSnapshot} from "./mesh-placements.mjs";
import {openProject} from "./bsp-project.mjs";

export function restoreHeights(root){
  const {regions}=JSON.parse(fs.readFileSync(path.join(root,"content/Maps/placements.json")));
  const jobs=["17_22","17_23"].map(id=>{
    const bytes=fs.readFileSync(path.join(root,"content/Maps",id,"Terrain/height.bin"));
    const matches=regions.filter(r=>r.id===id);
    if(matches.length!==1||createHash("sha256").update(bytes).digest("hex")!==matches[0].heightHash)
      throw Error("Height does not match placements: "+id);
    return [path.join(root,"assets/world/regions",id,"terrain/height.bin"),bytes];
  });
  for(const [file,bytes] of jobs){
    fs.mkdirSync(path.dirname(file),{recursive:true});
    exportFile(root,file,bytes);
  }
}

// Startup uses this cheap presence check. A manual rebuild still verifies digests.
export function needsRestore(root){
  const exists=name=>fs.existsSync(path.join(root,name));
  if(!exists("content/.registry/registry.json")||!exists("content/Maps/environment.json")||
     !exists("content/Maps/placements.json"))return false;
  const needed=["world/regions/17_22/bsp/scene.l2b","world/environment/lights.l2e",
    "world/environment/sky.ktx2","textures/terrain/diffuse.ktx2","meshes","registry"];
  for(const id of ["17_22","17_23"]){
    if(!exists("content/Maps/"+id+"/Terrain/height.bin"))return false;
    for(const file of ["height.bin","layers.l2t","weights.ktx2","chunks/manifest.json"])
      needed.push("world/regions/"+id+"/terrain/"+file);
  }
  return needed.some(name=>!exists("assets/"+name));
}

async function restore(){
  const root=fileURLToPath(new URL("../",import.meta.url));
  process.chdir(root);
  const startup=process.argv.includes("--if-missing");
  if(startup&&!needsRestore(root))return;
  const run=(cmd,args)=>execFileSync(cmd,args,{stdio:"inherit",windowsHide:true});
  const powershell=name=>run("powershell.exe",["-NoProfile","-ExecutionPolicy","Bypass","-File","scripts/"+name+".ps1"]);
  for(const name of ["Maps/environment.json","Maps/17_22/BSP/base/zones.bzp1",".registry/registry.json"])
    if(!fs.existsSync(path.join(root,"content",name)))throw Error("Missing Content input: "+name);
  restoreHeights(root);
  if(!startup||!fs.existsSync(".local/editor-tools/asset-index.exe"))powershell("build-asset-index");
  console.log("Restored manifest",restoreLibrary(root));
  const snapshot=placementSnapshot(root);
  console.log("Models",snapshot.models.length,"regions",snapshot.regions.map(r=>r.id));
  run(process.execPath,["scripts/prepare-terrain-materials.mjs"]);
  powershell("prepare-chunks");
  run(process.execPath,["scripts/prepare-environment.mjs"]);
  const scene=(await openProject(root)).release();
  const file=path.join(root,"assets/world/regions/17_22/bsp/scene.l2b");
  fs.mkdirSync(path.dirname(file),{recursive:true});
  exportFile(root,file,scene);
  console.log("BSP",scene.length,"bytes");
}

if(process.argv[1]&&pathToFileURL(process.argv[1]).href===import.meta.url)await restore();
