import { readMaterialProperties } from "./properties.mjs";
import { propertyTagStatus } from "./classes.mjs";
import { createHash } from "node:crypto";
// Evidence only: do not infer a class default from a mip length or a native byte pattern.
export function mipFormatCandidates(mips) {
  if (!Array.isArray(mips)||!mips.length) return [];
  return [0,3,5,7,8,10].filter(f=>mips.every(({width:w,height:h,bytes})=>{
    if(!Number.isInteger(w)||!Number.isInteger(h)||w<1||h<1||w>8192||h>8192)return false;
    const size=[3,7,8].includes(f)?Math.ceil(w/4)*Math.ceil(h/4)*(f===3?8:16):w*h*(f===10?2:f===5?4:1);
    return size===bytes;
  }));
}
function compactAt(data,start){
  let p=start;if(p>=data.length)throw Error("EOF");let b=data[p++],n=b&63;const sign=b&128;
  if(b&64)for(let i=0;i<4;i++){if(p>=data.length)throw Error("EOF");b=data[p++];if(i===3&&(b&224))throw Error("overflow");n+=(b&(i===3?31:127))*2**(6+7*i);if(!(b&128)||i===3)break;}
  if(n>2147483647)throw Error("overflow");return {value:sign?-n:n,next:p};
}
// Three observed compact fields precede the enum list in Engine.u; do not
// interpret the third as a specific runtime field until native metadata is audited.
export function readEnumEvidence(raw,names,exports) {
  let pos=0;
  const next=()=>{const r=compactAt(raw,pos);pos=r.next;return r.value;};
  const first=next(), second=next(), third=next();
  if(names[first]!=="None"||second!==0||third<0||(third>0&&!exports[third-1]))throw Error("unsupported enum prefix");
  const count=next();
  if(count<1||count>128)throw Error("enum count");
  const values=Array.from({length:count},()=>{
    const name=names[next()];
    if(typeof name!=="string"||! /^[A-Z][A-Z0-9]*_/.test(name))throw Error("enum name");
    return name;
  });
  if(pos!==raw.length||new Set(values).size!==values.length)throw Error("enum extent or duplicate");
  return {prefix:[first,second,third],values};
}
// Observed ByteProperty native descriptor from Engine.u. Exact extent required.
export function readByteEnumBinding(raw,names,exports) {
  let pos=0;
  const next=()=>{const r=compactAt(raw,pos);pos=r.next;return r.value;};
  const first=next(),second=next(),third=next();
  if(names[first]!=="None"||second!==0||third<0||(third>0&&!exports[third-1]))throw Error("unsupported byte property prefix");
  if(pos+8>raw.length)throw Error("truncated byte property");
  const arrayDim=raw.readInt32LE(pos),flags=raw.readUInt32LE(pos+4);pos+=8;
  const category=names[next()],enumRef=next(),e=exports[enumRef-1];
  if(arrayDim!==1||typeof category!=="string"||pos!==raw.length||!e||e.classPath!=="Core.Enum")throw Error("unsupported byte enum binding");
  return {enumRef,enumPath:e.path,arrayDim,flags,category};
}
// ObjectProperty uses the same observed field prefix as ByteProperty, with a class ref.
export function readObjectPropertyBinding(raw,names,exports,imports) {
  let pos=0;
  const next=()=>{const r=compactAt(raw,pos);pos=r.next;return r.value;};
  const first=next(),second=next(),third=next();
  if(names[first]!=="None"||second!==0||third<0||(third>0&&!exports[third-1]))throw Error("unsupported object property prefix");
  if(pos+8>raw.length)throw Error("truncated object property");
  const arrayDim=raw.readInt32LE(pos),flags=raw.readUInt32LE(pos+4);pos+=8;
  const category=names[next()],classRef=next(),e=classRef>0?exports[classRef-1]:imports[-classRef-1];
  if(arrayDim<1||arrayDim>65536||typeof category!=="string"||pos!==raw.length||!e?.path||
     (classRef>0?e.classRef!==0:e.className!=="Class"))throw Error("unsupported object property binding");
  return {classRef,classPath:e.path,arrayDim,flags,category};
}
export function readPaletteEvidence(data,names,e) {
  if(!e||e.classPath!=="Engine.Palette")throw Error("not a local palette");
  const r=readMaterialProperties(data,names,e);
  const end=e.offset+e.size,tail=data.subarray(e.offset+r.tagBytes,end);
  const count=compactAt(tail,0);
  if(count.value!==256||tail.length-count.next!==256*4)throw Error("unsupported palette layout");
  return {entries:256,bytes:1024,sha256:createHash("sha256").update(tail.subarray(count.next)).digest("hex")};
}
function enumCandidates(raw,names){
  const candidates=[];
  for(let start=0;start<Math.min(9,raw.length);start++)try{
    const count=compactAt(raw,start);if(count.value<1||count.value>128)continue;
    let p=count.next;const values=[];
    for(let i=0;i<count.value;i++){const n=compactAt(raw,p);p=n.next;if(typeof names[n.value]!=="string")throw Error("name");values.push(names[n.value]);}
    if(p===raw.length&&new Set(values).size===values.length&&values.every(x=>/^[A-Z][A-Z0-9]*_/.test(x)))candidates.push({start,values});
  }catch{}
  return candidates;
}
function defaultCandidates(raw,names,e,exports){
  const declared=new Set(exports.filter(x=>x.outer===e.ref&&x.classPath?.endsWith("Property")).map(x=>x.name));
  const out=[];
  for(let start=Math.max(0,raw.length-128);start<raw.length-1;start++)try{
    const r=readMaterialProperties(raw,names,{offset:start,size:raw.length-start});
    if(r.nativeBytes===0&&r.tags.length&&r.tags.every(t=>declared.has(t.name)&&t.decoded.kind!=="unsupported"))out.push({start,tags:r.tags.map(t=>({name:t.name,decoded:t.decoded}))});
  }catch{}
  return out.slice(0,8);
}
export function collectEngineEvidence({data,names,exports}) {
  const exact=new Set(["Engine.Material","Engine.RenderedMaterial","Engine.BitmapMaterial","Engine.Texture","Engine.BitmapMaterial.Format","Engine.Texture.Format","Engine.Shader","Engine.FinalBlend","Engine.Combiner","Engine.TexModifier","Engine.TexModifier.M","Engine.TexPanner"]);
  const selected=exports.filter(e=>exact.has(e.path)||(["Engine.Shader.Diffuse","Engine.Shader.Opacity","Engine.Modifier.Material","Engine.Texture.Palette","Engine.Material.DefaultMaterial","Engine.TexModifier.M","Engine.Shader.ZWrite","Engine.Shader.SpecularPower","Engine.Texture.DetailScale"].includes(e.path))||(["Engine.Shader.OutputBlending","Engine.FinalBlend.FrameBufferBlending","Engine.Combiner.CombineOperation","Engine.Combiner.AlphaOperation","Engine.TexModifier.TexCoordSource"].includes(e.path))||(e.classPath==="Core.Enum"&&/\.(ETextureFormat|EOutputBlending|EFrameBufferBlending|EColorOperation|EAlphaOperation|ETexCoordSrc)$/.test(e.path||""))||(e.classPath==="Core.Struct"&&e.name==="Matrix"));
  return selected.map(e=>{
    const raw=data.subarray(e.offset,e.offset+e.size);
    return {path:e.path,ref:e.ref,classPath:e.classPath,superPath:e.superPath,size:e.size,
      ...(e.classPath==="Core.ByteProperty"?{enumBinding:(()=>{try{return readByteEnumBinding(raw,names,exports);}catch(error){return {error:error.message};}})()}:{}),
      ...(e.classPath==="Core.Enum"?{enumCandidates:enumCandidates(raw,names),orderedEnum:(()=>{try{return readEnumEvidence(raw,names,exports);}catch(error){return {error:error.message};}})()}:{}),
      ...(e.classRef===0?{defaultCandidates:defaultCandidates(raw,names,e,exports)}:{}),
      headHex:raw.subarray(0,Math.min(96,raw.length)).toString("hex"),
      tailHex:raw.subarray(Math.max(0,raw.length-128)).toString("hex")};
  });
}
export function collectMaterialEvidence(report) {
  const missingFormats={},matrices={},samples=[],paletteEvidence={localPalette:0,other:0,absent:0,validated256:0,validationErrors:0};
  for(const p of report.packages)for(const m of p.materials){
    if(m.texture&&!m.texture.error&&m.texture.format===null){
      const ids=mipFormatCandidates(m.texture.mips);
      const k=ids.join(",")||"none";
      missingFormats[k]=(missingFormats[k]||0)+1;
      const palette=m.properties?.tags?.find(t=>t.name==="Palette");
      if(!palette)paletteEvidence.absent++;
      else if(palette.reference?.status==="local"&&palette.reference.target?.classPath==="Engine.Palette")paletteEvidence.localPalette++;
      else paletteEvidence.other++;
      if(m.paletteEvidence?.entries===256)paletteEvidence.validated256++;
      else if(m.paletteEvidence?.error)paletteEvidence.validationErrors++;
    }
    for(const t of m.properties?.tags||[]){
      if(t.structName!=="Matrix"||t.name!=="M")continue;
      const raw=Buffer.from(t.rawHex,"hex"),k=String(raw.length);
      matrices[k]=(matrices[k]||0)+1;
      if(samples.length<4){
        const floats=raw.length%4===0&&raw.length<=128?Array.from({length:raw.length/4},(_,i)=>raw.readFloatLE(i*4)):null;
        samples.push({path:m.path,bytes:raw.length,rawHex:t.rawHex,float32Words:floats?.every(Number.isFinite)?floats:null});
      }
    }
  }
  return {missingFormatCandidates:missingFormats,paletteEvidence,matrixPayloadSizes:matrices,matrixSamples:samples,
    note:"Mip sizes are candidate evidence only; Matrix float32 words are not validated transform semantics."};
}

export function inspectMatrixFields(raw,names){
  const parse=raw=>readMaterialProperties(raw,names,{offset:0,size:raw.length});
  const outer=parse(raw);
  return {nativeBytes:outer.nativeBytes,fields:outer.tags.map(t=>({name:t.name,structName:t.structName,children:t.type===10?parse(Buffer.from(t.rawHex,"hex")).tags.map(x=>({name:x.name,value:x.decoded})):null}))};
}

// Apply only explicit ordinal evidence, never fill missing values or runtime defaults.
export function annotateEnumTags(report,engineEvidence,packages) {
  const values=new Map(engineEvidence.filter(x=>x.orderedEnum?.values).map(x=>[x.path,x.orderedEnum.values]));
  const bindings=new Map(engineEvidence.filter(x=>x.enumBinding?.enumPath).map(x=>[x.path,x.enumBinding]));
  const classes=new Map();
  for(const p of packages)for(const e of p.exports)if(e.classRef===0&&e.path){
    if(classes.has(e.path.toLowerCase()))classes.set(e.path.toLowerCase(),null);
    else classes.set(e.path.toLowerCase(),e);
  }
  let annotated=0,outOfRange=0;
  for(const p of report.packages)for(const m of p.materials)for(const t of m.properties?.tags||[]){
    if(t.decoded.kind!=="byte"||t.index!==null)continue;
    let cls=m.classPath;const seen=new Set();
    while(cls&&!seen.has(cls.toLowerCase())&&seen.size<64){
      seen.add(cls.toLowerCase());
      const b=bindings.get(cls+"."+t.name);
      if(b){
        const list=values.get(b.enumPath);
        if(list){const ordinal=t.decoded.value; t.enumEvidence={enumPath:b.enumPath,ordinal,name:list[ordinal]??null,status:list[ordinal]!==undefined?"serialized-order":"out-of-range"};if(list[ordinal]!==undefined)annotated++;else outOfRange++;}
        break;
      }
      cls=classes.get(cls.toLowerCase())?.superPath;
    }
  }
  return {annotated,outOfRange,bindings:bindings.size,enumLists:values.size};
}

// A recurring native byte sequence in this Engine.u revision is followed by a
// compact name list and candidate tagged defaults. Its semantic role is not proven.
// Never use this search result as a general UClass deserializer.
export function inspectClassLayout({data,names,exports},classIndex) {
  const marker=Buffer.from("0201028203","hex");
  const rows=[];
  for(const e of exports){
    if(e.classRef!==0||classIndex.materialClass(e.path).kind!=="material")continue;
    const raw=data.subarray(e.offset,e.offset+e.size);
    const offsets=[];for(let i=raw.indexOf(marker);i>=0;i=raw.indexOf(marker,i+1)){offsets.push(i);if(offsets.length>8)break;}
    const r={path:e.path,ref:e.ref,superPath:e.superPath,size:e.size,markerOffsets:offsets,status:"unverified"};
    if(offsets.length===1){
      try{
        let pos=offsets[0]+marker.length;
        const next=()=>{const n=compactAt(raw,pos);pos=n.next;return n.value;};
        const count=next();
        if(count<0||count>32)throw Error("candidate name list limit");
        const list=Array.from({length:count},()=>{const n=names[next()];if(typeof n!=="string")throw Error("invalid candidate name");return n;});
        const start=pos,parsed=readMaterialProperties(raw,names,{offset:start,size:raw.length-start});
        if(parsed.nativeBytes!==0)throw Error("candidate tail not consumed");
        const seen=new Set();
        for(const t of parsed.tags){
          const k=JSON.stringify([t.name.toLowerCase(),t.index??0]);
          if(seen.has(k)||propertyTagStatus(classIndex.property(e.path,t.name),t.type)!=="type-matched"||t.decoded.kind==="unsupported")throw Error("candidate property mismatch");
          seen.add(k);
        }
        r.status="candidate";r.names=list;r.start=start;
        r.tags=parsed.tags.map(t=>({...t,owner:classIndex.property(e.path,t.name).owner}));
      }catch(error){r.error=error.message;}
    }
    rows.push(r);
  }
  return rows;
}
export function inspectObjectBindings({data,names,exports,imports},classIndex) {
  const bindings=[];
  for(const e of exports){
    if(e.classPath!=="Core.ObjectProperty"||e.outer<=0)continue;
    const owner=exports[e.outer-1];
    if(!owner||owner.classRef!==0||classIndex.materialClass(owner.path).kind!=="material")continue;
    const source={path:e.path,ref:e.ref,owner:owner.path,name:e.name};
    try{bindings.push({...source,...readObjectPropertyBinding(data.subarray(e.offset,e.offset+e.size),names,exports,imports)});}
    catch(error){bindings.push({...source,error:error.message});}
  }
  return bindings;
}
export function auditObjectTypes(report,bindings,classIndex) {
  const byPath=new Map(bindings.filter(b=>!b.error).map(b=>[b.path.toLowerCase(),b]));
  const counts={},issues=[];
  const bump=k=>counts[k]=(counts[k]||0)+1;
  for(const p of report.packages)for(const m of p.materials)for(const t of m.properties?.tags||[]){
    if(t.decoded.kind!=="object")continue;
    const b=byPath.get(t.declaration?.path?.toLowerCase());
    let status;
    if(!b)status="binding-unavailable";
    else if(t.reference?.status==="null")status="null";
    else if(!["local","external"].includes(t.reference?.status))status="unresolved";
    else status=classIndex.isA(t.reference.target?.classPath,b.classPath);
    t.objectTypeEvidence={status,expected:b?.classPath??null,actual:t.reference?.target?.classPath??null,declarationRef:b?.ref??null};
    bump(status);
    if(!["exact","derived","null"].includes(status))issues.push({material:m.path,tag:t.name,...t.objectTypeEvidence});
  }
  return {counts,bindings:bindings.length,readBindings:byPath.size,issues:issues.slice(0,20)};
}
