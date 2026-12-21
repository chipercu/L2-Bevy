import fs from "node:fs";
import {pathToFileURL} from "node:url";
import {clientRoot} from "./client-sources.mjs";
import {planLibrary} from "./asset-library.mjs";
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
try{const doc=await planImport();process.send?.(doc);}
catch(e){console.error("Расчёт не завершён · "+e.message);process.exitCode=1;}
