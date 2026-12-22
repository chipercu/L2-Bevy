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

// Audit only the two observed single-channel tails. Never feed these bytes
// into rendered geometry. Require a bijection on ordered XYZ bit patterns.
export function compareCorners(tail,end,stream,indices,uv){
  const faces=indices.length/6;
  if(!Number.isInteger(faces)||faces<1||faces>8191)return null;
  const count=faces<64?Buffer.from([faces]):Buffer.from([64|(faces&63),faces>>6]);
  const start=tail.length-9-84*faces;
  const header=start-count.length-4;
  if(header<0||tail.readUInt32LE(header)!==end-9||
    !tail.subarray(header+4,start).equals(count)||
    !tail.subarray(-9).equals(Buffer.from('080000000000000000','hex')))return null;
  const records=new Map();
  for(let i=0;i<faces;i++){
    const at=start+84*i,key=tail.toString('hex',at,at+36);
    if(records.has(key)||tail.readUInt32LE(at+36)!==1)return null;
    records.set(key,at+40);
  }
  const seen=new Map(),conflicts=new Set();
  let invalid=0,repeated=0,nonFinite=0,validChanged=0;
  for(let i=0;i<faces;i++){
    const ids=[0,2,4].map(k=>indices.readUInt16LE(6*i+k));
    const key=ids.map(id=>stream.toString('hex',24*id,24*id+12)).join('');
    const at=records.get(key);
    if(!records.delete(key))return null;
    for(const [j,id] of ids.entries()){
      const src=uv.subarray(id*8,id*8+8),other=tail.subarray(at+8*j,at+8*j+8);
      const finite=b=>Number.isFinite(b.readFloatLE())&&Number.isFinite(b.readFloatLE(4));
      if(finite(src)){
        if(!src.equals(other))validChanged++;
        continue;
      }
      invalid++;
      if(src.equals(other))repeated++;
      if(!finite(other))nonFinite++;
      if(seen.has(id)&&!seen.get(id).equals(other))conflicts.add(id);
      seen.set(id,other);
    }
  }
  return {faces,invalid,repeated,nonFinite,validChanged,conflictingVertices:conflicts.size};
}

// Independent reference: group records by ordered XYZ and section, then
// disambiguate with the original UV1 prefix only (never previous guesses).
export function completeUV1(tail,base,stream,indices,sections,channels,prefix){
  const faces=indices.length/6,size=60+24*channels;
  if(faces<64||faces>=8192||![2,3].includes(channels))return null;
  const tag=Buffer.from([64|(faces&63),faces>>6]);
  let start;
  for(let i=tail.indexOf(tag,4);i>=0;i=tail.indexOf(tag,i+1)){
    if(tail.readUInt32LE(i-4)!==base+i+2+size*faces)continue;
    if(start!==undefined)return null;
    start=i+2;
  }
  if(start===undefined||start+size*faces>tail.length)return null;
  const groups=new Map(),used=new Set(),pairs=new Map();
  for(let i=0;i<faces;i++){
    const at=start+i*size;
    if(tail.readUInt32LE(at+36)!==channels)return null;
    const key=tail.toString('hex',at,at+36)+':'+tail.readUInt32LE(at+size-8);
    if(!groups.has(key))groups.set(key,[]);
    const group=groups.get(key);
    if(group.length>=8)return null;
    group.push(at);
  }
  const pair=(at,j)=>tail.subarray(at+64+j*8,at+72+j*8);
  for(const s of sections){
    for(let i=s.first;i<s.first+3*s.faces;i+=3){
      const ids=[0,1,2].map(k=>indices.readUInt16LE(2*(i+k)));
      const key=ids.map(id=>stream.toString('hex',24*id,24*id+12)).join('')+':'+s.slot;
      const matches=groups.get(key)?.filter(at=>ids.every((id,j)=>
        8*id>=prefix.length||pair(at,j).equals(prefix.subarray(8*id,8*id+8))));
      if(matches?.length!==1||used.has(matches[0]))return null;
      const [at]=matches;
      used.add(at);
      for(const [j,id] of ids.entries()){
        const p=pair(at,j);
        if(pairs.has(id)&&!pairs.get(id).equals(p))return null;
        if(!Number.isFinite(p.readFloatLE())||!Number.isFinite(p.readFloatLE(4)))return null;
        pairs.set(id,p);
      }
    }
  }
  if(used.size!==faces||pairs.size!==stream.length/24)return null;
  return Buffer.concat(Array.from({length:pairs.size},(_,i)=>pairs.get(i)));
}

// Explain unresolved slots without inferring a UV channel or substituting assets.
export function bindingEvidence(path,paths,byId,lookup){
  const seen=new Set(),unresolved=[],coordinates=[];
  function visit(a,requested,from){
    if(!a){
      unresolved.push({from,path:requested,status:lookup(requested)});
      return;
    }
    if(seen.has(a.id))return;
    seen.add(a.id);
    for(const tag of a.ir?.tags??[]){
      if(tag.name==='TexCoordSource')coordinates.push({path:a.path,value:tag.value});
    }
    for(const link of a.links??[]){
      if(link.targetId||link.path)visit(byId.get(link.targetId),link.path,a.path);
    }
  }
  const key=path?.toLowerCase();
  if(paths.has(key)&&!paths.get(key))return {status:'ambiguous-registry'};
  visit(paths.get(key),path,null);
  return {status:unresolved.length?'unresolved':'graph-review',unresolved,coordinates};
}
