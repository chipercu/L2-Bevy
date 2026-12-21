// Conservative package dependencies. Typed imports are table references,
// so a dependency here does not imply that a particular mesh uses the slot.
import {packageName} from "../tools/l2-world-extractor/materials/package-tables.mjs";

const totals=()=>({mesh:0,material:0,texture:0,other:0,new:0,changed:0,verified:0,
  registered:0,repair:0,qualified:0,conflict:0,unsupported:0,working:0,runtime:0});
const lower=s=>s.toLowerCase();
function add(map,key,value){
  if(!map.has(key))map.set(key,[]);
  map.get(key).push(value);
}

export function analyze(packages,library,free){
  const stems=new Map(),exports=new Map(),reverse=new Map();
  const rows=packages.map(p=>{
    const row={file:p.file,bytes:p.bytes,hash:p.hash,...totals(),other:p.other??0,
      large:p.bytes>64*1024*1024,dependencies:[],issues:[],formats:[],revisit:[]};
    if(p.error)row.issues.push({reason:"unreadable",detail:p.error});
    add(stems,lower(packageName(p.file)),row);
    for(const o of p.objects??[])add(exports,lower(o.path),{row,o});
    return row;
  });
  const identities=new Map(),present=new Set();
  for(const candidates of exports.values())for(const {o} of candidates){
    const id=candidates.length>1?o.scoped:o.id;
    if(id)identities.set(id,(identities.get(id)??0)+1);
  }
  const total=totals();
  const blocked=new Set(),dirty=new Set();
  for(const [i,p] of packages.entries()){
    const row=rows[i],deps=new Set(),problems=new Map(),duplicates=new Map();
    const ambiguous=stems.get(lower(packageName(p.file))).length!==1;
    if(ambiguous)row.issues.push({reason:"duplicate-package"});
    for(const o of p.objects??[]){
      row[o.kind]++;
      const key=lower(o.path),repeat=exports.get(key).length>1;
      const id=repeat?o.scoped:o.id;
      const conflict=id?identities.get(id)!==1:repeat;
      const lookup=repeat?"@"+id:key;
      present.add(lookup);
      const prev=library.entries.get(lookup);
      const outer=o.palette&&stems.get(lower(o.palette.split(".")[0]))?.filter(t=>t.file.toLowerCase().endsWith(".utx"));
      const partner=outer?.length===1?outer[0]:null;
      if(o.palette){
        if(!partner)row.issues.push({reason:outer?.length?"ambiguous":"missing",path:o.palette,expected:"Engine.Palette"});
        else deps.add(partner.file);
      }
      const stale=prev?.palette&&(!partner||partner.hash!==prev.palette.packageHash||
        partner.file!==prev.palette.file||o.palette!==prev.palette.path);
      const state=conflict?"conflict":!prev?"new":
        stale||prev.hash!==p.hash||prev.ref!==o.ref||prev.classPath!==o.classPath||
        lower(prev.file)!==lower(p.file)?"changed":prev.state;
      row[state]++;
      if(repeat&&!conflict)row.qualified++;
      if(conflict){
        const group=duplicates.get(key)??{reason:"duplicate-object",path:o.path,count:0};
        group.count++;
        duplicates.set(key,group);
      }
      if(state==="repair"||state==="changed")row.revisit.push({path:o.path,state});
      if(o.kind!=="texture")continue;
      if(o.problem){
        row.unsupported++;
        problems.set(o.problem,(problems.get(o.problem)??0)+1);
      }else if(state!=="verified"){
        row.working+=o.working;
        row.runtime+=o.runtime;
      }
    }
    row.issues.push(...duplicates.values());
    row.formats=[...problems].map(([reason,count])=>({reason,count}));
    for(const [path,expected] of p.imports??[]){
      const found=exports.get(lower(path))??[];
      const typed=found.filter(a=>lower(a.o.classPath)===lower(expected));
      const reason=!found.length?"missing":!typed.length?"class":typed.length>1?"ambiguous":null;
      if(reason)row.issues.push({reason,path,expected});
      // Count all matching candidates for budgeting. Never select a winner.
      for(const {row:target} of typed)if(target!==row)deps.add(target.file);
    }
    row.dependencies=[...deps].sort();
    for(const file of deps)add(reverse,file,row.file);
    if(row.issues.some(x=>x.reason!=="duplicate-package")||row.unsupported)blocked.add(row.file);
    if(row.revisit.length)dirty.add(row.file);
    for(const key of Object.keys(total))total[key]+=row[key];
  }
  // Iteration over a Set visits appended items and also terminates on cycles.
  for(const group of [blocked,dirty])for(const file of group)
    for(const dependent of reverse.get(file)??[])group.add(dependent);
  for(const row of rows){
    row.review=blocked.has(row.file);
    row.recheck=dirty.has(row.file);
  }
  const byFile=new Map(rows.map(p=>[p.file,p]));
  const scope=new Set(rows.filter(p=>/\.usx$/i.test(p.file)).map(p=>p.file));
  const meshes={count:0,working:0,runtime:0,unsupported:0,review:0,large:0};
  for(const file of scope){
    const p=byFile.get(file);
    p.meshScope=true;
    for(const name of p.dependencies)scope.add(name);
    meshes.count++;
    meshes.working+=p.working;
    meshes.runtime+=p.runtime;
    meshes.unsupported+=p.unsupported;
    meshes.large+=Number(p.large);
    meshes.review+=Number(p.review);
  }
  const absent=[...library.entries.keys()].filter(key=>!present.has(key));
  return {schema:1,revision:library.revision,free,total,packages:rows,meshes,absent,
    source:rows.reduce((n,r)=>n+r.bytes,0),unreadable:packages.filter(p=>p.error).length,
    cached:packages.filter(p=>p.cached).length,large:rows.filter(r=>r.large).length,
    imports:packages.reduce((n,p)=>n+(p.imports?.length??0),0),
    issues:rows.reduce((n,p)=>n+p.issues.length,0),review:blocked.size,recheck:dirty.size};
}

const gib=n=>(n/1024**3).toFixed(2).replace(".",",")+" ГиБ";
export function summary(doc){
  const t=doc.total,m=doc.meshes;
  const lines=[
    "План импорта · "+doc.packages.length+" пакетов ("+gib(doc.source)+") · таблиц из кэша "+doc.cached,
    "Текстуры "+t.texture+" · материалы "+t.material+" · модели "+t.mesh+" · прочие объекты "+t.other,
    "Новые "+t.new+" · изменены "+t.changed+" · проверены файлы "+t.verified+" · только в реестре "+t.registered+" · восстановить "+t.repair+" · конфликты ID "+t.conflict,
    "Нет среди прочитанных объектов текущего источника "+doc.absent.length+" · старые записи сохранены",
    "Разделены по ID "+t.qualified+" · ссылки USX/UTX "+doc.imports+" · замечания "+doc.issues+" · пакетов для проверки с зависимостями "+doc.review+" · перепроверить после изменений "+doc.recheck,
    "Не прочитано пакетов "+doc.unreadable+" · потоковое чтение свыше 64 МиБ "+doc.large+" · текстур без оценки "+t.unsupported,
    "Свободно "+gib(doc.free)+" · исходные уровни до сжатия "+gib(t.working)+" · KTX2 до сжатия "+gib(t.runtime),
    "USX со связями · "+m.count+" пакетов · RGBA "+gib(m.working)+" · KTX2 до сжатия "+gib(m.runtime)+" · без оценки "+m.unsupported+" текстур",
    "Оценка новых данных текстур без дедупликации, геометрии и временных файлов. Итог зависит от сжатия.",
    "Библиотека не изменена. Отчёт по пакетам сохранён в target/editor-cache/import-plan/report.json"
  ];
  if(t.runtime>doc.free)lines.push("Рабочие текстуры до сжатия превышают свободное место. Требуется выборочная подготовка.");
  else if(2*t.runtime>doc.free)lines.push("Без сжатия две копии KTX2 превышают свободное место. Рекомендуется выборочная подготовка.");
  return lines.join("\n");
}
