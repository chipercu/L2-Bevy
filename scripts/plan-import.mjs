import fs from "node:fs";
import {pathToFileURL} from "node:url";
import {clientRoot} from "./client-sources.mjs";
import {history,registry} from "./content-tree.mjs";
import {inventory} from "./plan-inventory.mjs";

export function analyze(packages,library,free){
  const input={packages,revision:library.revision,entries:library.entries&&Object.fromEntries(library.entries),free};
  return JSON.parse(registry(process.cwd(),["--import-plan"],Buffer.from(JSON.stringify(input))));
}

const gib=n=>(n/1024**3).toFixed(2).replace(".",",")+" ГиБ";
export function summary(doc){
  const t=doc.total,m=doc.meshes;
  const lines=[
    "План импорта · "+doc.packages.length+" пакетов ("+gib(doc.source)+")",
    "Текстуры "+t.texture+" · материалы "+t.material+" · модели "+t.mesh+" · прочие объекты "+t.other,
    "Новые "+t.new+" · изменены "+t.changed+" · проверены файлы "+t.verified+" · только в реестре "+t.registered+" · восстановить "+t.repair+" · конфликты ID "+t.conflict,
    "Нет среди прочитанных объектов текущего источника "+doc.absent.length+" · старые записи сохранены",
    "Разделены по ID "+t.qualified+" · ссылки USX/UTX "+doc.imports+" · замечания "+doc.issues+" · пакетов для проверки с зависимостями "+doc.review+" · перепроверить после изменений "+doc.recheck,
    "Не прочитано пакетов "+doc.unreadable+" · потоковое чтение свыше 64 МиБ "+doc.large+" · текстур без оценки "+t.unsupported,
    "Свободно "+gib(doc.free)+" · исходные уровни до сжатия "+gib(t.working)+" · KTX2 до сжатия "+gib(t.runtime),
    "USX со связями · "+m.count+" пакетов · RGBA "+gib(m.working)+" · KTX2 до сжатия "+gib(m.runtime)+" · без оценки "+m.unsupported+" текстур",
    "Оценка новых данных текстур без дедупликации, геометрии и временных файлов. Итог зависит от сжатия.",
    "Библиотека не изменена. План доступен до конца текущего сеанса."
  ];
  if(t.runtime>doc.free)lines.push("Рабочие текстуры до сжатия превышают свободное место. Требуется выборочная подготовка.");
  else if(2*t.runtime>doc.free)lines.push("Без сжатия две копии KTX2 превышают свободное место. Рекомендуется выборочная подготовка.");
  return lines.join("\n");
}

export async function planImport(){
  const project=process.cwd();
  const root=clientRoot(project);
  if(!root||process.env.L2_EDITOR_IMPORT_ROOT!==root)throw Error("Источник изменился. Обновите настройки.");
  const packages=await inventory(project,root,(i,n,file)=>console.log(i+" / "+n+" · "+file));
  const library={revision:history(project)?.current??null};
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
