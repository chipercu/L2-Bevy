// Analyze explicit reference topology. Reference cycles are diagnostic, not shader execution cycles.
const cmp=(a,b)=>a<b?-1:a>b?1:0;
export function analyzeDependencies(nodes){
  const byId=new Map(),forward=new Map(),reverse=new Map();
  for(const n of nodes){
    if(!n.id)continue;
    if(byId.has(n.id))throw Error("duplicate material id");
    byId.set(n.id,n);forward.set(n.id,new Set());reverse.set(n.id,new Set());
  }
  let brokenTargets=0,explicitMaterialEdges=0,selfEdges=0;
  for(const n of nodes){
    if(!n.id)continue;
    for(const e of n.edges||[]){
      if(e.kind!=="material")continue;
      explicitMaterialEdges++;
      if(!byId.has(e.targetId)){brokenTargets++;continue;}
      forward.get(n.id).add(e.targetId);reverse.get(e.targetId).add(n.id);
      if(e.targetId===n.id)selfEdges++;
    }
  }
  // Iterative Kosaraju: no recursive traversal of untrusted object graphs.
  const visited=new Set(),order=[];
  for(const id of [...byId.keys()].sort(cmp)){
    if(visited.has(id))continue;
    visited.add(id);const stack=[[id,forward.get(id).values()]];
    while(stack.length){
      const [current,iter]=stack.at(-1),v=iter.next();
      if(v.done){order.push(current);stack.pop();}
      else if(!visited.has(v.value)){visited.add(v.value);stack.push([v.value,forward.get(v.value).values()]);}
    }
  }
  const done=new Set(),cycles=[];
  for(const id of order.reverse()){
    if(done.has(id))continue;
    const stack=[id],component=[];done.add(id);
    while(stack.length){
      const v=stack.pop();component.push(v);
      for(const from of reverse.get(v))if(!done.has(from)){done.add(from);stack.push(from);}
    }
    if(component.length>1||forward.get(id).has(id))cycles.push(component.sort(cmp));
  }
  cycles.sort((a,b)=>cmp(a[0],b[0]));
  // Classify cycles by the actual serialized property names. This is not a GPU evaluation graph.
  const cycleDetails=cycles.map(ids=>{
    const members=new Set(ids),counts=new Map(),classes=new Set();
    for(const id of ids){
      const n=byId.get(id);
      classes.add(n.source?.classPath??"(unknown)");
      for(const e of n.edges||[])if(e.kind==="material"&&members.has(e.targetId)){
        const name=e.property??"(unknown)";
        counts.set(name,(counts.get(name)||0)+1);
      }
    }
    const properties=[...counts].sort((a,b)=>cmp(a[0],b[0])).map(([property,count])=>({property,count}));
    const animationLinkOnly=classes.size===1&&classes.has("Engine.Texture")&&properties.length>0&&properties.every(x=>["AnimNext","AnimCurrent"].includes(x.property));
    return {nodes:ids.length,firstId:ids[0],classes:[...classes].sort(cmp),properties,classification:animationLinkOnly?"texture-animation-links":"unclassified-reference-cycle"};
  });
  const shared=[...reverse].filter(([,v])=>v.size>1).map(([id,v])=>({id,users:v.size})).sort((a,b)=>b.users-a.users||cmp(a.id,b.id));
  const summary={nodes:byId.size,explicitMaterialEdges,uniqueMaterialEdges:[...forward.values()].reduce((n,s)=>n+s.size,0),
    brokenTargets,selfEdges,cyclicComponents:cycles.length,cyclicNodes:cycles.reduce((n,c)=>n+c.length,0),
    sharedTargets:shared.length,topSharedTargets:shared.slice(0,10)};
  return {summary,cycles,cycleDetails,closure(id,{limit=4096}={}){
    if(!Number.isInteger(limit)||limit<1||limit>65536)throw Error("closure limit");
    if(!byId.has(id))return {status:"unknown-root",ids:[]};
    const seen=new Set([id]),stack=[id];let truncated=false,unresolved=0;
    while(stack.length&&!truncated){
      const current=stack.pop();
      for(const e of byId.get(current).edges||[])if(e.kind==="unresolved"||(e.kind==="material"&&!byId.has(e.targetId)))unresolved++;
      for(const next of forward.get(current)){
        if(seen.has(next))continue;
        if(seen.size>=limit){truncated=true;break;}
        seen.add(next);stack.push(next);
      }
    }
    return {status:truncated?"limit":unresolved?"incomplete":"complete",ids:[...seen].sort(cmp),unresolved};
  }};
}
