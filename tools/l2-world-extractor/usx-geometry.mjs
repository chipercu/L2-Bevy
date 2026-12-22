import {invalidUsage,compareCorners,completeUV1} from './usx-uv-diagnostics.mjs';
// Version/license pairs with observed exports passing the complete indexed UV
// render-stream checks. Do not infer support for other layouts in a package.
const observedLicenses=new Map([
  [118,[0,11]],[123,[12,14,15,16,18,19,20,22,23,25,28,31,33,35,36,37]],
  [125,[38,39]],[127,[39]],[128,[39]],[130,[40]],[131,[40]],[132,[40]]
]);
// Reference layout: UEViewer, Unreal/UnrealMesh/UnMesh2.{h,cpp}.
// The remaining native data is opaque and never interpreted as collision.
import {cursor,readMaterialProperties} from "./materials/properties.mjs";

function requireValue(ok,what){
  if(!ok)throw Error("Invalid USX "+what);
}

function materialRefs(tags,names,pkg){
  const entries=tags.filter(t=>t.name==="Materials");
  requireValue(entries.length===1&&entries[0].type===9,"Materials");
  const data=Buffer.from(entries[0].rawHex,"hex");
  const c=cursor(data,0,data.length),count=c.compact();
  requireValue(count>0&&count<=1024,"material count");
  const slots=Array.from({length:count},()=>{
    const inner=readMaterialProperties(data,names,{offset:c.pos(),size:c.left()});
    c.take(inner.tagBytes);
    const props=inner.tags.filter(t=>t.name==="Material");
    requireValue(props.length<=1&&(!props.length||props[0].decoded.kind==="object"),"material link");
    const ref=props[0]?.decoded.ref??null;
    const path=(ref<0?pkg.imports[-ref-1]:pkg.exports[ref-1])?.path??null;
    requireValue(!ref||path,"material path");
    return {ref,path};
  });
  requireValue(!c.left(),"material extent");
  return slots;
}

export function geometry(pkg,{data,names},e,recover=false){
  const partialUV=[],shortNormals=[];
  requireValue(observedLicenses.get(pkg.version)?.includes(pkg.license),"version");
  requireValue(e?.classPath==="Engine.StaticMesh"&&e.size<=64*1024*1024,"export");
  const {tagBytes,tags}=readMaterialProperties(data,names,e);
  const slots=materialRefs(tags,names,pkg);
  const c=cursor(data,e.offset+tagBytes,e.offset+e.size);
  const u16=()=>c.take(2).readUInt16LE();
  const box=c.take(25);
  requireValue(box[24]===1,"bounds");
  c.take(16); // bounding sphere
  requireValue(c.compact()===slots.length,"section count");
  const sections=slots.map((material,slot)=>{
    const flags=c.take(4).readUInt32LE();
    const first=u16(),lo=u16(),hi=u16(),aux=u16(),faces=u16();
    requireValue(flags===0,"section mode");
    return {slot,material,first,lo,hi,aux,faces};
  });
  requireValue(box.equals(c.take(25)),"repeated bounds");
  const count=c.compact();
  requireValue(count>=3&&count<=65536,"vertex count");
  const stream=c.take(count*24);
  c.take(4);
  for(let i=0;i<2;i++){
    const n=c.compact();
    requireValue(n===count||n===0,"color count");
    c.take(n*4+4);
  }
  const channels=c.compact();
  requireValue(channels>=1&&channels<=4,"UV layout");
  const invalidUV=[];
  const [uv,...additional]=Array.from({length:channels},(_,i)=>{
    const n=c.compact();
    requireValue(n===count||(recover&&i>0&&n>0&&n<count),"UV count");
    if(n<count)partialUV.push([i,n]);
    else requireValue(!partialUV.length,"UV gap");
    const data=c.take(n*8);
    requireValue(c.take(4).readUInt32LE()===i,"UV channel");
    c.take(4);
    const bad=[];
    for(let at=0;at<data.length;at+=8){
      if(!Number.isFinite(data.readFloatLE(at))||!Number.isFinite(data.readFloatLE(at+4)))bad.push(at/8);
    }
    if(bad.length)invalidUV.push({channel:i,vertices:bad});
    return data;
  });
  const indexCount=c.compact();
  requireValue(indexCount>=3&&indexCount<=3_000_000&&indexCount%3===0,"index count");
  const indices=c.take(2*indexCount);
  c.take(4);
  const secondary=c.compact();
  requireValue(secondary>=0&&secondary<=6_000_000,"secondary count");
  c.take(2*secondary+4);
  const modelRef=c.compact();
  requireValue(!modelRef||(recover&&pkg.exports[modelRef-1]?.classPath==="Engine.Model"),"stream end");
  const min=[Infinity,Infinity,Infinity],max=min.map(x=>-x);
  const position=i=>[0,4,8].map(k=>stream.readFloatLE(24*i+k));
  const normal=i=>[12,16,20].map(k=>stream.readFloatLE(24*i+k));
  const zero=new Set();
  for(let i=0;i<count;i++){
    const p=position(i),len=Math.hypot(...normal(i));
    requireValue(p.every(Number.isFinite),"attributes");
    if(len===0)zero.add(i);
    else if(recover&&len<0.01)shortNormals.push(i);
    else requireValue(Math.abs(1-len)<0.001,"normal");
    for(let k=0;k<3;k++){
      min[k]=Math.min(min[k],p[k]);
      max[k]=Math.max(max[k],p[k]);
    }
  }
  requireValue([...min,...max].every((v,k)=>v===box.readFloatLE(k*4)),"vertex bounds");
  let offset=0;
  for(const s of sections){
    if(!s.faces)continue;
    requireValue(s.first===offset&&s.hi<count&&s.lo<=s.hi&&offset+3*s.faces<=indexCount,"section range");
    let low=count,high=-1;
    for(let j=0;j<s.faces;j++){
      const ids=[0,1,2].map(k=>indices.readUInt16LE(2*(offset+k)));
      low=Math.min(low,...ids);high=Math.max(high,...ids);
      if(!recover&&ids.some(i=>zero.has(i))){
        const [a,b,d]=ids.map(position);
        // A zero normal is allowed only on a triangle with exactly zero area.
        for(let k=0;k<3;k++){
          const l=(k+1)%3;
          requireValue((b[k]-a[k])*(d[l]-a[l])===(d[k]-a[k])*(b[l]-a[l]),"zero normal on face");
        }
      }
      offset+=3;
    }
    if(recover&&s.lo<=low&&s.hi<high&&high<count&&s.aux===s.faces){
      s.sourceBounds=[s.lo,s.hi];
      s.lo=low;s.hi=high;
    }
    requireValue(low===s.lo&&high===s.hi,"section extrema");
  }
  requireValue(offset===indexCount,"section coverage");
  // Keep strict rejection. Diagnostics refer only to verified index ranges.
  if(invalidUV.length){
    const problems=invalidUsage(invalidUV,indices,sections);
    const end=e.offset+e.size;
    const cornerAudit=channels===1?compareCorners(data.subarray(c.pos(),end),end,stream,indices,uv):null;
    throw Object.assign(Error("UV value"),{problems,channels,count,modelRef,cornerAudit});
  }
  const restored=partialUV[0]?.[0]===1?
    completeUV1(data.subarray(c.pos(),e.offset+e.size),c.pos(),stream,indices,sections,channels,additional[0]):null;
  additional.length-=partialUV.length;
  if(restored)additional.push(restored);
  return {modelRef,partialUV,shortNormals,count,indexCount,position,normal,indices,uv,additional,sections,zeroNormals:[...zero],
    renderEnd:c.pos()-e.offset,opaqueBytes:c.left()};
}
