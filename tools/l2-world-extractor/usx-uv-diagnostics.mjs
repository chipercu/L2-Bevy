// Diagnostics for the independent USX reference reader. Never repair UVs.
export function invalidUsage(invalidUV,indices,sections){
  return invalidUV.map(({channel,vertices})=>{
    const bad=new Set(vertices),used=new Set(),affected=[];
    for(const {first,faces,slot,material} of sections){
      const ids=new Set();
      for(let k=first;k<first+3*faces;k++){
        const id=indices.readUInt16LE(2*k);
        if(bad.has(id)){ids.add(id);used.add(id);}
      }
      if(ids.size)affected.push({slot,material:material.path,count:ids.size});
    }
    return {channel,invalid:vertices.length,used:used.size,affected};
  });
}

// A verified section maximum proves an overrun, not UV-to-vertex correspondence.
export function classify(partialUV,slots){
  const first=partialUV[0][0];
  let unknown=false,required=0,overruns=0;
  for(const {need,hi} of slots){
    if(need==='texture')continue;
    if(!Number.isInteger(need)){unknown=true;continue;}
    if(need<first)continue;
    required++;
    const channel=partialUV.find(([i])=>i===need);
    if(channel&&hi>=channel[1])overruns++;
  }
  return {status:required?'required':unknown?'unknown':'no-explicit-use',required,overruns,unknown};
}
