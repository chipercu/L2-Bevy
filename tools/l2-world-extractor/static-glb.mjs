import {exportTemp} from "../../scripts/export-temp.mjs";
import fs from "node:fs";
import {spawnSync} from "node:child_process";
import {clientFile,clientRoot} from "../../scripts/client-sources.mjs";
import path from "node:path";
import {fileURLToPath,pathToFileURL} from "node:url";
import {fillTextures,importBatch,importSurfaces,meshFolder,publishMeshes,libraryCatalog,rebuildLibrary} from "../../scripts/asset-library.mjs";
import {createHash} from "node:crypto";
import {scanPackage} from "./materials/package-tables.mjs";
import {openRanges,streamGraph} from "../../scripts/package-ranges.mjs";
import {loadInventory} from "./static-mesh.mjs";

const hash=data=>createHash("sha256").update(data).digest("hex");

// Bounded batches use one worker per package slice. The worker receives decoded
// bytes, a basename and source identities. It cannot choose output locations.
export function* nativeMeshes(root,file,sha,data,selected){
  const exe=path.resolve(root,".local/editor-tools/asset-index.exe");
  for(let start=0;start<selected.length;){
    let end=start,total=0;
    do{
      total+=selected[end].size;
      end++;
    }while(end<selected.length&&end-start<256&&total+selected[end].size<=32*1024*1024);
    const header=Buffer.alloc(8),refs=Buffer.alloc((end-start)*4);
    header.writeUInt32LE(data.length);
    header.writeUInt32LE(end-start,4);
    for(let i=start;i<end;i++)refs.writeInt32LE(selected[i].ref,4*(i-start));
    const {status,stdout,stderr,error}=spawnSync(exe,["--export-usx",file,sha],{
      input:Buffer.concat([header,data,refs]),windowsHide:true,maxBuffer:128*1024*1024,timeout:120000
    });
    if(error)throw error;
    if(status!==0)throw Error("USX · "+file+" · "+stderr.toString("utf8").trim());
    let at=0;
    for(let i=start;i<end;i++){
      if(at+4>stdout.length)throw Error("Incomplete mesh response");
      const n=stdout.readUInt32LE(at);
      at+=4;
      if(!n||n>16*1024*1024||at+n>stdout.length)throw Error("Invalid mesh response size");
      const bytes=stdout.subarray(at,at+n);
      at+=n;
      if(bytes.toString("ascii",0,4)==="glTF"){
        if(n<28||bytes.readUInt32LE(8)!==n||bytes.readUInt32LE(12)>n-28)throw Error("Invalid GLB response");
        const doc=JSON.parse(bytes.toString("utf8",20,20+bytes.readUInt32LE(12)));
        const {source,sections,zeroNormals,faceNormals=[],partialUV=[],shortNormals=[]}=doc.meshes[0].extras;
        if(source.file!==file||source.packageHash!==sha||source.ref!==selected[i].ref||
           source.path!==selected[i].path||source.classPath!=="Engine.StaticMesh")throw Error("USX identity mismatch");
        yield {bytes,sections,zeroNormals,faceNormals,partialUV,shortNormals,vertices:doc.accessors[0].count,uvSets:doc.bufferViews.length-3,
          triangles:sections.reduce((sum,s)=>sum+s.faces,0)};
      }else{
        const reason=bytes.toString("utf8");
        if(!reason.startsWith("Invalid USX "))throw Error("Unexpected mesh response");
        yield {error:reason};
      }
    }
    if(at!==stdout.length)throw Error("Trailing mesh data");
    start=end;
  }
}

// Feed only the packages used by this export. The registry shares the index
// executable with the source inspector. No machine-specific path enters JSON.
function assetGraph(root,client,inputs,models){
  const parts=[];
  let total=0;
  function frame(bytes){
    total+=bytes.length;
    if(total>256*1024*1024)throw Error("Объём пакетов для связей превышает 256 МиБ");
    const word=Buffer.alloc(4);
    word.writeUInt32LE(bytes.length);
    parts.push(word,bytes);
  }
  function add(file,sha,roots,data){
    frame(Buffer.from([file,sha,roots].join("\t")));
    frame(data);
  }
  const wanted=new Set();
  for(const {file,sha,rows,data} of inputs){
    const roots=rows.map(({ref,sections})=>{
      for(const s of sections)if(s.material.ref<0)wanted.add(s.material.path.split(".")[0].toLowerCase());
      return ref+":"+sections.map(s=>s.material.ref).join(",");
    });
    add("StaticMeshes/"+file,sha,roots.join(";"),data);
  }
  const files=[];
  for(const folder of ["Textures","SysTextures"]){
    const dir=clientFile(folder,client);
    if(!dir||!fs.existsSync(dir))continue;
    for(const name of fs.readdirSync(dir).sort()){
      if(/\.utx$/i.test(name))files.push({stem:name.slice(0,-4).toLowerCase(),relative:folder+"/"+name});
    }
  }
  const exe=path.resolve(root,".local/editor-tools/asset-index.exe");
  function build(){
    const input=Buffer.concat([...parts,Buffer.alloc(4)]);
    const {status,stdout,stderr,error}=spawnSync(exe,["--asset-graph"],{
      input,windowsHide:true,maxBuffer:33*1024*1024,timeout:60000
    });
    if(error)throw error;
    if(status!==0)throw Error("Реестр ресурсов · "+stderr.toString("utf8").trim());
    return JSON.parse(stdout);
  }
  let registry;
  // Follow cross-package inputs discovered by Rust. Every file enters the batch once.
  for(let depth=0;depth<16;depth++){
    const next=files.filter(f=>wanted.has(f.stem));
    if(!next.length&&registry)break;
    for(const {relative} of next){
      const file=clientFile(relative,client);
      const meta=file&&fs.lstatSync(file);
      if(!meta?.isFile()||meta.size>256*1024*1024-total)throw Error("Недоступен пакет для связей "+relative);
      const source=fs.readFileSync(file);
      add(relative,hash(source),"",scanPackage(source,relative,{tableReader:bytes=>bytes}));
    }
    registry=build();
    wanted.clear();
    for(const asset of registry.assets)for(const link of asset.links){
      if(link.status==="missing-package")wanted.add(link.path.split(".")[0].toLowerCase());
    }
    if(!wanted.size)break;
  }
  verifyGraph(registry,inputs,models);
  return registry;
}

function verifyGraph(registry,inputs,models){
  const meshes=new Map(registry.assets.filter(a=>a.kind==="mesh").map(a=>[a.packageHash+":"+a.ref,a]));
  for(const m of models){
    const asset=meshes.get(m.packageHash+":"+m.ref);
    if(!asset||asset.path!==m.path)throw Error("Не совпадает модель "+m.path);
    m.assetId=asset.id;
  }
  // Cross-check Rust's signed-reference lookup against the GLB section metadata.
  for(const {sha,rows} of inputs)for(const {ref,sections} of rows){
    const links=meshes.get(sha+":"+ref).links;
    if(links.length!==sections.length||links.some((link,i)=>link.slot!==sections[i].slot||
       (link.ref??null)!==sections[i].material.ref||(link.path??null)!==sections[i].material.path))
      throw Error("Не совпадают слоты материалов "+ref);
  }
  return registry;
}

// Limit retained USX bytes while leaving room for UTX inputs in each
// 256 MiB graph. Only identical records may be shared between passes.
export function mergeGraphs(graphs){
  const records=new Map();
  for(const graph of graphs){
    if(graph.schema!==1)throw Error("Неизвестная схема связей");
    for(const asset of graph.assets){
      const old=records.get(asset.id);
      if(old&&JSON.stringify(old)!==JSON.stringify(asset))throw Error("Различаются связи "+asset.path);
      records.set(asset.id,asset);
    }
  }
  const assets=[...records.values()].sort((a,b)=>a.id<b.id?-1:a.id>b.id?1:0);
  let issues=0;
  for(const asset of assets){
    if(asset.kind==="unsupported")issues++;
    for(const link of asset.links)if(!["absent","null","local","external"].includes(link.status))issues++;
  }
  return {schema:1,issues,assets};
}

// ADR 146. Only downgrade a confirmed decoder error for the exact source
// revision. A repaired export (including one supported by a newer decoder)
// goes through the normal success path.
const excludedUV0=new Map([
  ["f35de0cf513c389e9fed3ef54bb9cf1426a186d71099be49a48351cb0102076d",
    {ref:32,path:"FX_E_S.Flameset.fx_e_fire_ani10"}],
  ["e9cd5ad6d2733bbf84c0ed94665a4754822da1f004e5db00be05823eadc1f720",
    {ref:4,path:"Steel_castle_Ctower_S.Iron_C_side_cap"}]
]);

export function excludedMeshError(sha,entry,error){
  const known=excludedUV0.get(sha);
  return !!known&&error==="Invalid USX non-finite UV"&&
    entry.classPath==="Engine.StaticMesh"&&entry.ref===known.ref&&entry.path===known.path;
}

function encodePackage(root,file,sha,selected,dir,models,errors,warnings){
  let raw;
  const pkg=scanPackage(fs.readFileSync(file),path.basename(file),{textureMetadata:false,onPackage:r=>raw=r});
  if(pkg.sha256!==sha)throw Error("USX changed during export");
  const rows=[];
  if(!selected)selected=pkg.exports.filter(e=>e.classPath==="Engine.StaticMesh").map(e=>({
    file:path.basename(file),packageHash:sha,ref:e.ref,path:e.path,classPath:e.classPath
  }));
  const exports=selected.map(t=>pkg.exports[t.ref-1]);
  let i=0,excluded=0;
  for(const g of nativeMeshes(root,path.basename(file),sha,raw.data,exports)){
    const t=selected[i++];
    const entry=exports[i-1];
    if(t.path!==entry.path)throw Error("USX changed during export");
    if(g.error){
      if(excludedMeshError(sha,entry,g.error)){
        excluded++;
        warnings.push(t.path+" · исключено из импорта: повреждён UV0 (ADR 146)");
      }else errors.push({path:t.path,error:g.error});
      continue;
    }
    rows.push({ref:t.ref,sections:g.sections});
    const {bytes}=g,digest=hash(bytes);
    const dest=path.join(dir,digest+".glb");
    if(!fs.existsSync(dest))fs.writeFileSync(dest,bytes,{flag:"wx"});
    if(hash(fs.readFileSync(dest))!==digest)throw Error("GLB verification failed");
    models.push({...t,digest,...(g.uvSets>1?{uvSets:g.uvSets}:{}),vertices:g.vertices,triangles:g.triangles,bytes:bytes.length});
    const corrected=g.sections.filter(s=>s.sourceBounds).length;
    if(corrected)warnings.push(t.path+" · границы секций по индексам: "+corrected);
    if(g.partialUV.length)warnings.push(t.path+" · неполные исходные UV: "+g.partialUV.map(([i,n])=>(i<g.uvSets?"восстановлен ":"пропущен ")+"UV"+i+" ("+n+"/"+g.vertices+")").join(", "));
    const generated=new Set(g.faceNormals);
    const preserved=g.shortNormals.filter(i=>!generated.has(i)).length;
    if(preserved)warnings.push(t.path+" · сохранено направление коротких нормалей: "+preserved);
    if(g.faceNormals.length)warnings.push(t.path+" · нормали по треугольникам: "+g.faceNormals.length);
    const unused=g.zeroNormals.filter(i=>!generated.has(i)).length;
    if(unused)warnings.push(t.path+" · нулевые нормали без треугольников ненулевой площади: "+unused);
  }
  return {rows,data:raw.data,excluded};
}

// Build a package independently of map placements into a fresh scratch project.
export async function compilePackage(root,workspace,client,group){
  const [entry]=group;
  const models=[],errors=[],warnings=[],files=[];
  const dir=meshFolder(workspace);
  fs.mkdirSync(dir,{recursive:true});
  const source=clientFile(entry.file,client);
  if(!source||!fs.lstatSync(source).isFile()||fs.statSync(source).size!==entry.bytes)
    throw Error("Изменился исходный файл "+entry.file);
  const {rows,excluded}=encodePackage(root,source,entry.hash,null,dir,models,errors,warnings);
  if(models.length+errors.length+excluded!==entry.mesh)throw Error("Число моделей отличается от плана");
  if(!models.length)return {models,errors,warnings};
  try{
    const roots=rows.map(({ref,sections})=>ref+":"+sections.map(s=>s.material.ref).join(",")).join(";");
    for(const p of group){
      const file=clientFile(p.file,client);
      if(!file)throw Error("Пакет недоступен "+p.file);
      const handle=openRanges(file,p.file,p.bytes);
      files.push({file:p.file,source:handle,roots:p===entry?roots:""});
      if(handle.hash!==p.hash)throw Error("Изменился пакет "+p.file+". Повторите расчёт.");
    }
    const registry=await streamGraph(path.resolve(root,".local/editor-tools/asset-index.exe"),files);
    verifyGraph(registry,[{sha:entry.hash,rows}],models);
    const revision=publishMeshes(root,workspace,{schema:1,models,registry,errors,warnings,unlinked:0});
    return {revision,models,errors,warnings,issues:registry.issues};
  }finally{for(const {source} of files)source.close();}
}

export function compileModels(root,workspace=root,client=clientRoot(root)){
  const job=exportTemp(workspace,"models");
  try{return importModels(root,workspace,client,job.dir);}
  finally{job.close();}
}

// The inventory supplies ordered unique package hashes. Only integer source
// IDs, export references and row indices cross the worker boundary.
export function planModels(root,sources,regions){
  const ids=new Map(),rows=regions.flatMap(r=>r.models);
  if(sources.size>65536||rows.length>1_000_000)throw Error("USX plan too large");
  for(const sha of sources.keys())ids.set(sha,ids.size+1);
  const input=Buffer.alloc(8+rows.length*8);
  input.writeUInt32LE(ids.size);
  input.writeUInt32LE(rows.length,4);
  rows.forEach((m,i)=>{
    if(m.status!=="external")return;
    const source=ids.get(m.target.packageHash);
    if(!source||!Number.isInteger(m.target.ref)||m.target.ref<1||m.target.ref>0x7fffffff)
      throw Error("Invalid USX inventory reference");
    input.writeUInt32LE(source,8+i*8);
    input.writeUInt32LE(m.target.ref,12+i*8);
  });
  const exe=path.resolve(root,".local/editor-tools/asset-index.exe");
  const {status,stdout,stderr,error}=spawnSync(exe,["--plan-usx"],{
    input,windowsHide:true,maxBuffer:8*1024*1024,timeout:30000
  });
  if(error)throw error;
  if(status!==0)throw Error("USX plan · "+stderr.toString("utf8").trim());
  let at=0;
  const read=()=>{
    if(at+4>stdout.length)throw Error("Incomplete USX plan");
    at+=4;
    return stdout.readUInt32LE(at-4);
  };
  const groups=[];
  for(const [sha,file] of sources){
    const count=read();
    if(!count)continue;
    if(count>(stdout.length-at)/4)throw Error("Invalid USX plan size");
    const selected=[];
    for(let i=0;i<count;i++){
      const row=rows[read()];
      if(row?.status!=="external"||row.target.packageHash!==sha)throw Error("Invalid USX plan source");
      selected.push(row.target);
    }
    groups.push({sha,file,selected});
  }
  if(at!==stdout.length)throw Error("Trailing USX plan data");
  return groups;
}

// Inventory sizes give the normal path a single planning round trip.
// An empty export can only reduce retained bytes before the next boundary.
// Replay with actual empty results before committing that boundary.
export function runGraphQueue(root,queue,encode,flush){
  if(!queue.length)return;
  if(queue.length>65536)throw Error("USX batch plan too large");
  const input=Buffer.alloc(4+queue.length*8);
  input.writeUInt32LE(queue.length);
  queue.forEach(({bytes,decoded},i)=>{
    input.writeUInt32LE(bytes,4+i*8);
    input.writeUInt32LE(decoded,8+i*8);
  });
  const exe=path.resolve(root,".local/editor-tools/asset-index.exe");
  function plan(){
    const {status,stdout,stderr,error}=spawnSync(exe,["--plan-usx-batches"],{
      input,windowsHide:true,maxBuffer:1024*1024,timeout:30000
    });
    if(error)throw error;
    if(status!==0)throw Error("USX batches · "+stderr.toString("utf8").trim());
    if(stdout.length!==queue.length||stdout[0]||stdout.some(x=>x>1))
      throw Error("Invalid USX batch response");
    return stdout;
  }
  let starts=plan(),changed=false;
  for(let i=0;i<queue.length;i++){
    if(starts[i]&&changed){
      starts=plan();
      changed=false;
    }
    if(starts[i])flush();
    if(!encode(queue[i])){
      input.writeUInt32LE(0,8+i*8);
      changed=true;
    }
  }
  flush();
}

function importModels(root,workspace,client,dir){
  const sources=new Map();
  const sizes=new Map();
  const inventory=loadInventory(root,sources,client,sizes);
  const graphs=[],inputs=[];
  const models=[],errors=[],warnings=[...inventory.warnings];
  let start=0;
  function flush(){
    if(!inputs.length)return;
    graphs.push(assetGraph(root,client,inputs,models.slice(start)));
    inputs.length=0;
    start=models.length;
  }
  fs.mkdirSync(dir,{recursive:true});
  const queue=planModels(root,sources,inventory.regions).map(group=>({...group,...sizes.get(group.sha)}));
  runGraphQueue(root,queue,({sha,file,selected,decoded})=>{
    const {rows,data}=encodePackage(root,file,sha,selected,dir,models,errors,warnings);
    if(data.length!==decoded)throw Error("USX decoded size changed");
    if(!rows.length)return false;
    inputs.push({file:path.basename(file),sha,rows,data});
    return true;
  },flush);
  const unlinked=inventory.regions.reduce((sum,r)=>sum+r.summary.actors-r.summary.resolved,0);

  if(!models.length)throw Error("Нет доступных моделей для экспорта. Проверьте USX");
  const registry=mergeGraphs(graphs);
  if(registry.issues)warnings.push("Проверьте связи ресурсов · "+registry.issues);
  const catalog={schema:1,models,errors,warnings,unlinked,registry};
  const dest=meshFolder(workspace);
  fs.mkdirSync(dest,{recursive:true});
  for(const name of fs.readdirSync(dir)){
    const file=path.join(dest,name);
    if(!fs.existsSync(file))fs.renameSync(path.join(dir,name),file);
  }
  publishMeshes(root,workspace,catalog);
  return libraryCatalog(workspace);
}

if(process.argv[1]&&pathToFileURL(process.argv[1]).href===import.meta.url){
  const root=fileURLToPath(new URL("../../",import.meta.url));
  if(process.argv[2]==="--placements"){
    try{
      const {buildPlacements}=await import("../../scripts/mesh-placements.mjs");
      const {report,changed,digest}=buildPlacements(root,root,process.env.L2_EDITOR_IMPORT_ROOT,process.argv[3]);
      console.log("Размещения · локальная проверка · "+(changed?"отчёт обновлён":"без изменений")+" · "+digest.slice(0,12));
      for(const region of report.regions){
        const {total,assigned,review,missingBuild=0,outside=0,scale=0,pivot=0}=region.counts;
        const other=total-assigned-missingBuild-outside-scale-pivot;
        console.log(region.id+" · в чанках "+assigned+" из "+total+" · чанков "+region.chunks.length+
          " · из размещённых требуют сверки "+review);
        console.log("Без сборки "+missingBuild+" · вне сетки "+outside+" · масштаб "+scale+
          " · PrePivot "+pivot+" · прочие пропуски "+other);
      }
      for(const {file,version,license,count} of report.missingByPackage.slice(0,5)){
        console.log(file+" ("+version+"/"+license+") · без сборки "+count);
      }
      console.log("Черновик · content/Maps/placements.json");
    }catch(error){console.error("Проверка размещений прервана · "+error.message);process.exitCode=1;}
  }else if(process.argv[2]==="--textures"){
    try{
      const client=clientRoot(root);
      if(!client||client!==process.env.L2_EDITOR_IMPORT_ROOT)throw Error("Проверьте активный источник");
      const result=await fillTextures(root,client,process.argv[3],console.log);
      console.log("Добавлено текстур · "+result.added+" · версия "+result.current.slice(0,12));
      if(result.added){
        const {importAnimations}=await import("../../scripts/texture-animations.mjs");
        const report=await importAnimations(root,result.current,client,console.log);
        if(report.issues.length)process.exitCode=2;
      }
    }catch(error){console.error(error.message);process.exitCode=1;}
  }else if(process.argv[2]==="--batch"){
    const started=performance.now();
    try{
      const report=await importBatch(root,root,process.env.L2_EDITOR_IMPORT_ROOT,process.argv[3],console.log);
      const reasons={
        "unsupported graph":"Неподдерживаемая схема материала",
        "unsupported shader settings":"Неподдерживаемые параметры шейдера",
        "direct alpha":"Текстура с альфа-каналом без режима прозрачности",
        "missing AlphaRef":"Не задан порог AlphaRef",
        "missing slot":"Нет ссылки в секции",
        "unsupported texture format":"Неподдерживаемый формат текстуры",
        "unsupported texture dimensions":"Неподдерживаемый размер текстуры"
      };
      const lines=report.rejected.map(r=>r.path+" → "+(r.input??r.asset)+" · "+(reasons[r.reason]??r.reason));
      const summary=[
        "Готово "+(report.ready+report.added)+" из "+report.total+" · новых "+report.added+
        " · ранее готовых "+report.ready+" · без материалов "+lines.length,
        "Разобрано пакетов "+report.packages+" · обработано ресурсов "+report.decoded+" · собрано файлов "+report.built,
        "За "+((performance.now()-started)/1000).toFixed(2)+" с · версия "+report.revision.slice(0,12)
      ];
      console.log([...summary,...lines].join("\n"));
      if(lines.length)process.exitCode=2;
    }catch(error){console.error("Импорт материалов прерван · "+error.message);process.exitCode=1;}
  }else if(process.argv[2]==="--surfaces"){
    try{
      const revision=importSurfaces(root,root,process.env.L2_EDITOR_IMPORT_ROOT,process.argv[3],process.argv[4]);
      console.log("Материалы модели готовы · версия "+revision.slice(0,12));
    }catch(error){console.error(error.message);process.exitCode=1;}
  }else if(process.argv[2]==="--rebuild"){
    const revision=rebuildLibrary(root);
    console.log("Сборка из локальных GLB · "+revision.slice(0,12));
    console.log("Моделей · "+libraryCatalog(root).models.length);
  }else{
    reportImport(compileModels(root,undefined,process.env.L2_EDITOR_IMPORT_ROOT||undefined));
  }
}

function reportImport(report){
  console.log("GLB · "+report.models.length+"   Треугольников · "+report.models.reduce((n,m)=>n+m.triangles,0)+
    "   Без привязки · "+report.unlinked+"   Ошибок · "+report.errors.length);
  console.log("Записей ресурсов · "+report.registry.assets.length+"   Проблем со связями · "+report.registry.issues);
  for(const warning of report.warnings)console.warn(warning);
  for(const e of report.errors)console.warn(e.path,e.error);
  if(report.errors.length)process.exitCode=2; // A partial catalog was published.
}
