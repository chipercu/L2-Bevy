// Candidate serialized class-tail defaults, not runtime initialization semantics.
// Never insert these into instance tags or infer a zero for an absent class value.
const fold=s=>s.toLowerCase();
const tagKey=t=>JSON.stringify([fold(t.name),t.index??0]);
const compare=(a,b)=>a<b?-1:a>b?1:0;
export function buildDefaultEvidence(report,classRows,source,classIndex,resolve){
  const summary={classes:classRows.length,candidateClasses:0,candidateTags:0,materialsWithCompleteChain:0,materialsWithIncompleteChain:0,explicitOverrides:0,inheritedCandidates:0,objectReferences:{},unresolvedObjectReferences:0};
  const rows=new Map();
  for(const row of classRows){
    const k=fold(row.path);
    if(rows.has(k)){rows.set(k,null);continue;}
    rows.set(k,row);
  }
  for(const row of rows.values()){
    if(!row||row.status!=="candidate")continue;
    summary.candidateClasses++;
    summary.candidateTags+=row.tags.length;
  }
  for(const p of report.packages)for(const m of p.materials){
    if(!m.properties?.tags)continue;
    const ancestry=classIndex.ancestry(m.classPath);
    // Material root is the boundary of this catalog, not the UE runtime root.
    const materialIndex=ancestry.chain.findIndex(x=>fold(x)==="engine.material");
    const chain=materialIndex<0?ancestry.chain:ancestry.chain.slice(0,materialIndex+1);
    const complete=materialIndex>=0&&chain.every(c=>rows.get(fold(c))?.status==="candidate");
    if(complete)summary.materialsWithCompleteChain++;else summary.materialsWithIncompleteChain++;
    const explicit=new Set(m.properties.tags.map(tagKey)),effective=new Map();
    for(const cls of [...chain].reverse()){
      const row=rows.get(fold(cls));
      if(row?.status!=="candidate")continue;
      for(const tag of row.tags){
        const property=classIndex.property(cls,tag.name);
        const item={name:tag.name,index:tag.index,decoded:tag.decoded,rawHex:tag.rawHex,type:tag.type,
          source:{file:source.file,packageSha256:source.sha256,classPath:cls,classRef:row.ref,tagOffset:row.start+tag.offset,declaredBy:property.owner??null}};
        if(tag.decoded.kind==="object"){
          item.reference=resolve(source.file,tag.decoded.ref);
        }
        effective.set(tagKey(tag),item);
      }
    }
    const inherited=[];
    for(const [k,item] of effective){
      if(explicit.has(k)){summary.explicitOverrides++;continue;}
      inherited.push(item);
      if(item.reference){
        const status=item.reference.status;
        summary.objectReferences[status]=(summary.objectReferences[status]||0)+1;
        if(!["local","external","null"].includes(status))summary.unresolvedObjectReferences++;
      }
    }
    inherited.sort((a,b)=>compare(fold(a.name),fold(b.name))||(a.index??0)-(b.index??0));
    summary.inheritedCandidates+=inherited.length;
    m.defaultsEvidence={status:"candidate-only",completeToMaterialRoot:complete,chain,inherited};
  }
  return summary;
}
