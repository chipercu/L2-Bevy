// Local placement report for the current library. Nothing in this file is
// served to the game. The native tool owns grid assignment and pose conversion.
import {spawnSync} from "node:child_process";
import {placementFile} from "./placement-file.mjs";
import {exportFile} from "./export-temp.mjs";
import {createHash} from "node:crypto";
import fs from "node:fs";
import path from "node:path";
import {loadInventory} from "../tools/l2-world-extractor/static-mesh.mjs";
import {libraryCatalog} from "./asset-library.mjs";

const hash=data=>createHash("sha256").update(data).digest("hex");
const key=asset=>asset.packageHash+":"+asset.ref;
const zero=[0,0,0];
function check(ok,reason="Неверные данные размещения"){
  if(!ok)throw Error(reason);
}

function convert(root,height,actors){
  const rows=actors.map(a=>[a.ref,...a.location,...(a.rotation??zero),a.drawScale??1,
    ...(a.drawScale3D??[1,1,1]),...(a.prePivot??zero)].join(" "));
  const length=Buffer.alloc(4);
  length.writeUInt32LE(height.length);
  const job=spawnSync(path.resolve(root,".local/editor-tools/asset-index.exe"),["--placements"],{
    input:Buffer.concat([length,height,Buffer.from(rows.join("\n"))]),
    windowsHide:true,encoding:"utf8",maxBuffer:32*1024*1024,timeout:60000
  });
  check(job.status===0,"Ошибка расчёта размещений · "+(job.error?.message??job.stderr?.slice(-300)));
  const output=job.stdout.trim();
  const records=output?output.split(/\r?\n/).map(s=>JSON.parse(s)):[];
  check(records.length===actors.length&&records.every((r,i)=>r.ref===actors[i].ref));
  return records;
}

function files(workspace,catalog){
  const builds=new Map();
  for(const model of catalog.models){
    const {game,assetId}=model;
    check(game&&/^[a-f0-9]{64}$/.test(game.digest)&&/^[a-f0-9]{16}$/.test(assetId),"Пересоберите модели");
    const file=path.join(workspace,"assets/meshes",game.digest+".l2m");
    const bytes=fs.readFileSync(file);
    check(bytes.length===game.bytes&&hash(bytes)===game.digest&&bytes.toString("ascii",0,4)==="L2M1"&&
      bytes.readBigUInt64LE(4)===BigInt("0x"+assetId),"Повреждена сборка модели "+model.path);
    check(!builds.has(key(model)));
    builds.set(key(model),model);
  }
  return builds;
}

function compileRegion(root,workspace,region,models){
  const name=region.map.file;
  check(/^\d\d_\d\d\.unr$/i.test(name)&&region.issues.length===0,"Проверьте таблицы карты "+name);
  const id=name.slice(0,5);
  const prefix=id.split("_").map(n=>Number(n).toString(16).padStart(4,"0")).join("");
  const targets=new Map(region.models.map(m=>[m.ref,m.target]));
  const height=fs.readFileSync(path.join(workspace,"content/Maps",id,"Terrain/height.bin"));
  const inputs=[],sources=[],rejected=[],chunks=new Map();
  const seen=new Set();
  for(const actor of region.actors){
    const {ref,levelIndex,location,rotation,drawScale,drawScale3D,prePivot,meshRef}=actor;
    check(Number.isInteger(ref)&&ref>0&&ref<=0xffffffff&&!seen.has(ref));
    seen.add(ref);
    const instanceId=prefix+ref.toString(16).padStart(8,"0");
    const target=targets.get(meshRef);
    const model=target&&models.get(key(target));
    const entry={instanceId,ref,levelIndex,meshRef,assetId:model?.assetId,
      source:{location,rotation,drawScale,drawScale3D,prePivot}};
    const reason=actor.error?"invalid":levelIndex==null?"outsideLevel":
      !target?"unresolved":!model?"missingBuild":null;
    if(reason){
      rejected.push({...entry,reason,package:target?.file,path:target?.path});
      continue;
    }
    check(model.path===target.path,"Изменилась привязка "+target.path);
    const review=[];
    if(rotation?.[0])review.push("pitch");
    if(rotation?.[2])review.push("roll");
    if(actor.tags.some(t=>t.name==="RotationRate"))review.push("rotationRate");
    if(rotation?.some(v=>v%4!==0))review.push("anglePrecision");
    inputs.push(actor);
    sources.push({...entry,review});
  }
  for(const [i,record] of convert(root,height,inputs).entries()){
    const entry=sources[i];
    if(record.reason){
      check(["scale","pivot","outside"].includes(record.reason));
      rejected.push({...entry,reason:record.reason});
      continue;
    }
    const {chunk,origin,position,rotation,scale}=record;
    if(scale[0]*scale[1]*scale[2]<0)entry.review.push("mirror");
    check(chunk.length===2&&chunk.every(Number.isSafeInteger)&&
      origin.length===3&&position.length===3&&scale.length===3&&rotation.length===4&&
      [...origin,...position,...rotation,...scale].every(Number.isFinite)&&
      Math.abs(Math.hypot(...rotation)-1)<1e-6);
    const k=chunk.join(",");
    if(!chunks.has(k))chunks.set(k,{index:chunk,origin,instances:[]});
    const group=chunks.get(k);
    check(group.origin.every((v,j)=>v===origin[j]));
    group.instances.push({...entry,position,rotation,scale});
  }
  const ordered=[...chunks.values()].sort((a,b)=>a.index[1]-b.index[1]||a.index[0]-b.index[0]);
  const assigned=ordered.flatMap(c=>c.instances);
  const review=assigned.filter(a=>a.review.length).length;
  const reasons={};
  for(const row of rejected)reasons[row.reason]=(reasons[row.reason]??0)+1;
  check(assigned.length+rejected.length===region.actors.length);
  return {id,mapHash:region.map.sha256,heightHash:hash(height),
    counts:{total:region.actors.length,assigned:assigned.length,review,...reasons},
    chunks:ordered,rejected:rejected.sort((a,b)=>a.ref-b.ref)};
}

// The editor reads a prepared local snapshot. It must work even if the source
// client has since been disconnected. Keep paths and source tags server-side.
export function placementSnapshot(workspace){
  const file=placementFile(workspace);
  const report=JSON.parse(fs.readFileSync(file,"utf8"));
  const catalog=libraryCatalog(workspace);
  check(report.schema===2&&report.revision&&report.revision===catalog.current);
  const ids=new Set(["17_22","17_23"]);
  const regions=report.regions.map(({id,heightHash,chunks})=>{
    check(ids.delete(id));
    check(heightHash===hash(fs.readFileSync(path.join(workspace,"content/Maps",id,"Terrain/height.bin"))));
    return {id,chunks:chunks.map(({index,origin,instances})=>({index,origin,
      instances:instances.map(({instanceId,assetId,position,rotation,scale})=>
        ({instanceId,assetId,position,rotation,scale}))}))};
  });
  check(!ids.size);
  const models=catalog.models.map(({assetId,vertices,triangles,game,uvSets})=>{
    check(/^[a-f0-9]{64}$/.test(game?.digest));
    return {assetId,vertices,triangles,game,...(uvSets?{uvSets}:{})};
  });
  return {revision:report.revision,regions,models};
}

// Editor startup needs only the models referenced by the prepared chunks.
// Keep catalog, offline build and release consumers on their complete snapshot.
export function sceneModels(snapshot){
  const ids=new Set();
  for(const region of snapshot.regions)for(const chunk of region.chunks){
    for(const actor of chunk.instances)ids.add(actor.assetId);
  }
  const models=snapshot.models.filter(m=>ids.delete(m.assetId));
  check(!ids.size,"Нет модели для размещения");
  return {...snapshot,models};
}

export function buildPlacements(root,workspace,client,revision){
  const catalog=libraryCatalog(workspace);
  check(revision&&catalog.current===revision,"Версия изменилась. Обновите библиотеку.");
  const inventory=loadInventory(root,null,client);
  check(inventory.regions.length===2&&!inventory.warnings.length,"Проверьте карты и пакеты активного источника");
  const models=files(workspace,catalog);
  const packages=new Set(inventory.packages.map(p=>p.sha256));
  check(models.size&&catalog.models.every(m=>packages.has(m.packageHash)),
    "Источник изменился. Повторите экспорт GLB.");
  const regions=inventory.regions.map(r=>compileRegion(root,workspace,r,models));
  const missing=new Map();
  for(const r of regions)for(const row of r.rejected){
    if(row.reason==="missingBuild")missing.set(row.package,(missing.get(row.package)??0)+1);
  }
  const missingByPackage=[...missing].map(([file,count])=>{
    const {version,license}=inventory.packages.find(p=>p.file===file);
    return {file,version,license,count};
  }).sort((a,b)=>b.count-a.count);
  const report={schema:2,transformsReviewed:false,revision,missingByPackage,regions};
  const bytes=Buffer.from(JSON.stringify(report)+"\n");
  const folder=path.join(workspace,"content/Maps");
  const file=path.join(folder,"placements.json");
  fs.mkdirSync(folder,{recursive:true});
  check(libraryCatalog(workspace).current===revision,"Версия изменилась. Обновите библиотеку.");
  const changed=!fs.existsSync(file)||!fs.readFileSync(file).equals(bytes);
  if(changed)exportFile(workspace,file,bytes);
  return {report,changed,digest:hash(bytes)};
}
