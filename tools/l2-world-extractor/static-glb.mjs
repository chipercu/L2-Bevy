import {exportTemp} from "../../scripts/export-temp.mjs";
import fs from "node:fs";
import {spawnSync} from "node:child_process";
import {clientFile,clientRoot} from "../../scripts/client-sources.mjs";
import path from "node:path";
import {fileURLToPath,pathToFileURL} from "node:url";
import {fillTextures,importBatch,importSurfaces,meshFolder,migrateLibrary,publishMeshes,libraryCatalog,rebuildLibrary} from "../../scripts/asset-library.mjs";
import {createHash} from "node:crypto";
import {scanPackage} from "./materials/package-tables.mjs";
import {openRanges,streamGraph} from "../../scripts/package-ranges.mjs";
import {geometry} from "./usx-geometry.mjs";
import {loadInventory} from "./static-mesh.mjs";

const hash=data=>createHash("sha256").update(data).digest("hex");
const padded=n=>Math.ceil(n/4)*4;

// One mesh, shared attribute accessors and a primitive per nonempty section.
// The source faces have clockwise front sides. Swapping Y/Z changes winding
// once, so the resulting glTF front sides are CCW without another index flip.
export function glb(g,source){
  const n=g.count;
  const start=32*n+padded(2*g.indexCount),extra=g.additional??[];
  const bin=Buffer.alloc(start+8*n*extra.length);
  const min=[Infinity,Infinity,Infinity],max=min.map(x=>-x);
  for(let i=0;i<n;i++){
    const p=g.position(i),normal=g.normal(i),len=Math.hypot(...normal);
    for(const [k,j] of [0,2,1].entries()){
      const x=Math.fround(p[j]/100);
      min[k]=Math.min(min[k],x);max[k]=Math.max(max[k],x);
      bin.writeFloatLE(x,i*12+k*4);
      // glTF requires unit normals. Preserve the source exception in extras.
      bin.writeFloatLE(len?normal[j]/len:Number(k===1),12*n+i*12+k*4);
    }
  }
  g.uv.copy(bin,24*n);
  g.indices.copy(bin,32*n);
  const bufferViews=[0,12*n,24*n,32*n].map((byteOffset,i)=>({
    buffer:0,byteOffset,byteLength:[12*n,12*n,8*n,2*g.indexCount][i],target:i===3?34963:34962
  }));
  const accessors=["VEC3","VEC3","VEC2"].map((type,bufferView)=>({type,bufferView,count:n,componentType:5126}));
  const attributes={POSITION:0,NORMAL:1,TEXCOORD_0:2};
  extra.forEach((data,i)=>{
    const byteOffset=start+i*8*n;
    data.copy(bin,byteOffset);
    const bufferView=bufferViews.push({buffer:0,byteOffset,byteLength:8*n,target:34962})-1;
    attributes["TEXCOORD_"+(i+1)]=accessors.push({type:"VEC2",bufferView,count:n,componentType:5126})-1;
  });
  Object.assign(accessors[0],{min,max});
  const materials=[],primitives=[];
  for(const s of g.sections){
    if(!s.faces)continue;
    const indices=accessors.push({bufferView:3,byteOffset:2*s.first,count:s.faces*3,componentType:5123,type:"SCALAR"})-1;
    const material=materials.push({name:s.material.path||"Slot "+s.slot,doubleSided:true,
      pbrMetallicRoughness:{baseColorFactor:[0.56,0.58,0.6,1],metallicFactor:0,roughnessFactor:0.8}})-1;
    primitives.push({attributes,indices,material,extras:{sourceSlot:s.slot}});
  }
  const doc={asset:{version:"2.0",generator:"L2-Bevy Static Mesh 1"},scene:0,scenes:[{nodes:[0]}],
    nodes:[{name:source.path,mesh:0}],meshes:[{name:source.path,primitives,
      extras:{source,sections:g.sections,zeroNormals:g.zeroNormals,renderEnd:g.renderEnd,opaqueBytes:g.opaqueBytes}}],
    buffers:[{byteLength:bin.length}],bufferViews,accessors,materials};
  const json=Buffer.from(JSON.stringify(doc)),size=padded(json.length);
  const header=Buffer.alloc(20+size+8,32);
  header.write("glTF");header.writeUInt32LE(2,4);header.writeUInt32LE(header.length+bin.length,8);
  header.writeUInt32LE(size,12);header.write("JSON",16);json.copy(header,20);
  header.writeUInt32LE(bin.length,20+size);header.write("BIN\0",24+size);
  return Buffer.concat([header,bin]);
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

function encodePackage(file,sha,selected,dir,models,errors,warnings){
  let raw;
  const pkg=scanPackage(fs.readFileSync(file),path.basename(file),{textureMetadata:false,onPackage:r=>raw=r});
  if(pkg.sha256!==sha)throw Error("USX changed during export");
  const rows=[];
  if(!selected)selected=pkg.exports.filter(e=>e.classPath==="Engine.StaticMesh").map(e=>({
    file:path.basename(file),packageHash:sha,ref:e.ref,path:e.path,classPath:e.classPath
  }));
  for(const t of selected){
    const e=pkg.exports[t.ref-1];
    let g;
    try{g=geometry(pkg,raw,e);}
    catch(err){errors.push({path:t.path,error:err.message});continue;}
    rows.push({ref:t.ref,sections:g.sections});
    const bytes=glb(g,t),digest=hash(bytes);
    const dest=path.join(dir,digest+".glb");
    if(!fs.existsSync(dest))fs.writeFileSync(dest,bytes,{flag:"wx"});
    if(hash(fs.readFileSync(dest))!==digest)throw Error("GLB verification failed");
    models.push({...t,digest,...(g.additional.length?{uvSets:g.additional.length+1}:{}),vertices:g.count,triangles:g.indexCount/3,bytes:bytes.length});
    if(g.zeroNormals.length)warnings.push(t.path+" · нулевые нормали на вырожденных гранях "+g.zeroNormals.length);
  }
  return {rows,data:raw.data};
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
  const {rows}=encodePackage(source,entry.hash,null,dir,models,errors,warnings);
  if(models.length+errors.length!==entry.mesh)throw Error("Число моделей отличается от плана");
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

function importModels(root,workspace,client,dir){
  const sources=new Map();
  const inventory=loadInventory(root,sources,client);
  const targets=new Map();
  for(const r of inventory.regions)for(const m of r.models){
    if(m.status!=="external")continue;
    const t=m.target;
    targets.set(t.packageHash+"-"+t.ref,t);
  }
  const graphs=[],inputs=[];
  const models=[],errors=[],warnings=[...inventory.warnings];
  let start=0,retained=0;
  function flush(){
    if(!inputs.length)return;
    graphs.push(assetGraph(root,client,inputs,models.slice(start)));
    inputs.length=0;
    start=models.length;
    retained=0;
  }
  fs.mkdirSync(dir,{recursive:true});
  for(const [sha,file] of sources){
    const selected=[...targets.values()].filter(t=>t.packageHash===sha);
    if(!selected.length)continue;
    if(retained+fs.statSync(file).size>48*1024*1024)flush();
    const {rows,data}=encodePackage(file,sha,selected,dir,models,errors,warnings);
    if(rows.length){
      inputs.push({file:path.basename(file),sha,rows,data});
      retained+=data.length;
    }
  }
  const unlinked=inventory.regions.reduce((sum,r)=>sum+r.summary.actors-r.summary.resolved,0);

  if(!models.length)throw Error("Нет доступных моделей для экспорта. Проверьте USX");
  flush();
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
    const revision=migrateLibrary(root)||rebuildLibrary(root);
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
