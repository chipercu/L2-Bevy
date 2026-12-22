import fs from "node:fs";
import {pathToFileURL} from "node:url";
import {clientRoot} from "./client-sources.mjs";
import {history,contentView} from "./content-tree.mjs";
import {workingKtx,textureDir} from "./texture-levels.mjs";
import {createHash} from "node:crypto";

export function planLibrary(root){
  const revision=history(root)?.current??null,entries=new Map();
  if(revision)for(const [key,entry,surface,digest] of contentView(root,revision,"plan")){
    if(surface&&digest){
      try{
        const image=workingKtx(textureDir(root),surface);
        if(createHash("sha256").update(image).digest("hex")===digest)entry.state="verified";
      }catch{/* Missing or corrupt texture stays marked for repair. */}
    }
    entries.set(key,entry);
  }
  return {revision,entries};
}
import {inventory} from "./plan-inventory.mjs";
import {analyze,summary} from "./import-plan.mjs";

export async function planImport(){
  const project=process.cwd();
  const root=clientRoot(project);
  if(!root||process.env.L2_EDITOR_IMPORT_ROOT!==root)throw Error("Источник изменился. Обновите настройки.");
  const packages=await inventory(project,root,(i,n,file)=>console.log(i+" / "+n+" · "+file));
  const library=planLibrary(project);
  const disk=fs.statfsSync(project);
  const doc=analyze(packages,library,disk.bavail*disk.bsize);
  if(clientRoot(project)!==root)throw Error("Источник изменился. Повторите расчёт.");
  console.log(summary(doc));
  return doc;
}

if(process.argv[1]&&pathToFileURL(process.argv[1]).href===import.meta.url)
try{
  const stream=process.env.L2_EDITOR_REPORT==="stdio";
  if(stream)console.log=console.error;
  const doc=await planImport();
  if(stream)process.stdout.write(JSON.stringify(doc));
}
catch(e){console.error("Расчёт не завершён · "+e.message);process.exitCode=1;}
