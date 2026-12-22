// Compare source directions and topology without rewriting vertices or indices.
export function normalEvidence(g){
  const sums=new Map([...g.shortNormals,...g.zeroNormals].map(id=>[id,[0,0,0]]));
  let oppositePairs=0;
  for(const {first,faces} of g.sections){
    const pending=new Map();
    for(let i=first;i<first+3*faces;i+=3){
      const ids=[0,1,2].map(k=>g.indices.readUInt16LE(2*(i+k)));
      if(!ids.some(id=>sums.has(id)))continue;
      const [a,b,c]=ids.map(id=>g.position(id));
      const [x,y,z]=b.map((v,k)=>v-a[k]),[u,v,w]=c.map((v,k)=>v-a[k]);
      const cross=[y*w-z*v,z*u-x*w,x*v-y*u];
      if(!Math.hypot(...cross))continue;
      for(const id of ids){
        const sum=sums.get(id);
        if(sum)cross.forEach((v,k)=>sum[k]+=v);
      }
      const p=ids.indexOf(Math.min(...ids));
      const [l,m,n]=[0,1,2].map(j=>ids[(p+j)%3]);
      const key=[l,m,n].join(),reverse=[l,n,m].join();
      if(pending.get(reverse)){
        pending.set(reverse,pending.get(reverse)-1);
        oppositePairs++;
      }else pending.set(key,(pending.get(key)??0)+1);
    }
  }
  // UE to glTF swaps Y/Z. Compare the source normal against the negated
  // source cross product since the basis change reverses handedness.
  let negative=0,nearTangent=0,noDirection=0;
  for(const id of g.shortNormals){
    const sum=sums.get(id);
    const length=Math.hypot(...sum);
    if(!length){noDirection++;continue;}
    const normal=g.normal(id);
    const cosine=normal.reduce((dot,v,k)=>dot-v*sum[k],0)/(length*Math.hypot(...normal));
    if(cosine<0)negative++;
    if(Math.abs(cosine)<0.2)nearTangent++;
  }
  return {oppositePairs,short:g.shortNormals.length,negative,nearTangent,noDirection};
}
