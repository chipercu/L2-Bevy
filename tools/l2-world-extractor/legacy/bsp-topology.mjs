// Exact directed-edge inventory, not a proof of solid validity.
export function topology(polygons){
 const edges=new Map();let degenerate=0;
 const key=v=>{if(!Array.isArray(v)||v.length!==3||!v.every(Number.isFinite))throw Error("invalid vertex");return JSON.stringify(v);};
 for(const p of polygons){
 if(p.vertices.length<3)throw Error("invalid polygon");
 const vs=p.vertices.map(key);
 for(let i=0;i<vs.length;i++){
 const a=vs[i],b=vs[(i+1)%vs.length];if(a===b)degenerate++;
 const k=a+"|"+b;edges.set(k,(edges.get(k)??0)+1);
 }
 }
 let unmatched=0,duplicate=0;
 for(const [k,n] of edges){const [a,b]=k.split("|");if(n!==1)duplicate++;if(edges.get(b+"|"+a)!==n)unmatched++;}
 return {polygonCount:polygons.length,degenerate,unmatched,duplicate,classification:polygons.length===1?"single-surface":edges.size&&!degenerate&&!unmatched&&!duplicate?"closed-edge-candidate":"requires-review"};
}
export function inventory(brushes){
 const rows=brushes.map(b=>({ref:b.ref,orderIndex:b.orderIndex,rawOperation:b.csgOper,...topology(b.polygons)}));
 const counts={};for(const row of rows)counts[row.classification]=(counts[row.classification]??0)+1;
 return {exactEdges:true,solidValidityVerified:false,counts,rows};
}
