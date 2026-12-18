// Original material audit catalog. Offline only; not a compiled runtime material IR.
import { createHash } from "node:crypto";
import { analyzeDependencies } from "./dependencies.mjs";
const compare=(a,b)=>a<b?-1:a>b?1:0;
const key=(file,ref)=>JSON.stringify([file,ref]);
const normalizedId=(pkg,path)=>encodeURIComponent(pkg.toLowerCase())+"/"+encodeURIComponent(path.toLowerCase());
export function buildMaterialCatalog(report){
  const entries=[],bySource=new Map(),idCounts=new Map(),packageCounts=new Map();
  for(const p of report.packages){
    const name=p.package.toLowerCase();
    packageCounts.set(name,(packageCounts.get(name)||0)+1);
    for(const m of p.materials){
      const candidateId=m.path?normalizedId(p.package,m.path):null;
      const sourceKey=key(p.file,m.ref);
      if(bySource.has(sourceKey))throw Error("duplicate source object "+sourceKey);
      const entry={p,m,sourceKey,candidateId,id:null};
      bySource.set(sourceKey,entry);entries.push(entry);
      if(candidateId)idCounts.set(candidateId,(idCounts.get(candidateId)||0)+1);
    }
  }
  for(const e of entries)if(e.candidateId&&idCounts.get(e.candidateId)===1&&packageCounts.get(e.p.package.toLowerCase())===1)e.id=e.candidateId;
  const summary={objects:entries.length,identified:0,identityConflicts:0,propertyErrors:0,edges:0,materialEdges:0,otherObjectEdges:0,nullEdges:0,unresolvedEdges:0};
  const nodes=entries.sort((a,b)=>compare(a.p.file,b.p.file)||a.m.ref-b.m.ref).map(({p,m,sourceKey,candidateId,id})=>{
    if(id)summary.identified++;else summary.identityConflicts++;
    const props=m.properties;
    if(!props||props.error)summary.propertyErrors++;
    const edges=[];
    for(const t of props?.tags||[]){
      if(t.decoded.kind!=="object")continue;
      summary.edges++;
      const r=t.reference, edge={property:t.name,index:t.index,offset:t.offset,signedRef:t.decoded.ref,status:r?.status??"unresolved"};
      if(r?.status==="null"){edge.kind="null";summary.nullEdges++;}
      else if(["local","external"].includes(r?.status)&&r.target){
        const target=bySource.get(key(r.target.file,r.target.ref));
        edge.targetSource=r.target;
        if(target?.id){edge.kind="material";edge.targetId=target.id;summary.materialEdges++;}
        else if(target){edge.kind="unresolved";edge.reason="target identity conflict";summary.unresolvedEdges++;}
        else{edge.kind="non-catalog-object";summary.otherObjectEdges++;}
      }else{
        edge.kind="unresolved";edge.reason=r?.status??"reference not resolved";
        if(r)edge.reference=r;
        summary.unresolvedEdges++;
      }
      edges.push(edge);
    }
    return {id,candidateId,sourceKey,source:{file:p.file,package:p.package,packageSha256:p.sha256,version:p.version,license:p.license,ref:m.ref,path:m.path,classPath:m.classPath,offset:m.offset,size:m.size,...(m.objectSha256?{objectSha256:m.objectSha256}:{})},
      properties:props??{error:"not inspected"},...(m.defaultsEvidence?{defaultsEvidence:m.defaultsEvidence}:{}),edges,...(m.texture?{texture:m.texture}:{}),...(m.paletteEvidence?{paletteEvidence:m.paletteEvidence}:{})};
  });
  const sources=report.packages.map(p=>({file:p.file,package:p.package,sha256:p.sha256,version:p.version,license:p.license})).sort((a,b)=>compare(a.file,b.file));
  const dependencies=analyzeDependencies(nodes);
  const content={schemaVersion:1,kind:"l2-original-material-audit",runtimeReady:false,
    identityPolicy:"case-folded package/full object path, percent encoded; ambiguous IDs are withheld",
    defaultsStatus:"not-authoritative",sources,nodes,dependencyDiagnostics:{...dependencies.summary,cycles:dependencies.cycles,cycleDetails:dependencies.cycleDetails}};
  const catalogSha256=createHash("sha256").update(JSON.stringify(content)).digest("hex");
  return {...content,summary:{...summary,catalogSha256}};
}
