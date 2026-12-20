import fs from "node:fs";
import path from "node:path";
import {clientRoot} from "./client-sources.mjs";
import {planLibrary} from "./asset-library.mjs";
import {planFolder,inventory,save} from "./plan-inventory.mjs";
import {analyze,summary} from "./import-plan.mjs";

async function run(){
  const project=process.cwd();
  const root=clientRoot(project);
  if(!root||process.env.L2_EDITOR_IMPORT_ROOT!==root)throw Error("Источник изменился. Обновите настройки.");
  const packages=await inventory(project,root,(i,n,file)=>console.log(i+" / "+n+" · "+file));
  const library=planLibrary(project);
  const disk=fs.statfsSync(project);
  const doc=analyze(packages,library,disk.bavail*disk.bsize);
  if(clientRoot(project)!==root)throw Error("Источник изменился. Повторите расчёт.");
  save(path.join(planFolder(project),"report.json"),doc);
  console.log(summary(doc));
}

try{await run();}
catch(e){console.error("Расчёт не завершён · "+e.message);process.exitCode=1;}
