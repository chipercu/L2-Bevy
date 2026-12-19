// Bounded instance-tag decoder. No defaults, native code, or unverified array layouts.
const MAX_TAGS=4096, MAX_TAG_BYTES=1024*1024, MAX_TOTAL_BYTES=4*1024*1024;
export function cursor(data,start,end){
  if(!Buffer.isBuffer(data)||!Number.isSafeInteger(start)||!Number.isSafeInteger(end)||start<0||end<start||end>data.length)throw Error("invalid property extent");
  let p=start;
  const take=n=>{if(!Number.isSafeInteger(n)||n<0||n>end-p)throw Error("truncated property");const b=data.subarray(p,p+n);p+=n;return b;};
  const byte=()=>take(1)[0];
  const compact=()=>{
    let b=byte(),n=b&63;const sign=b&128;
    if(b&64)for(let i=0;i<4;i++){b=byte();if(i===3&&(b&224))throw Error("compact overflow");n+=(b&(i===3?31:127))*2**(6+7*i);if(!(b&128)||i===3)break;}
    if(n>(sign?2147483648:2147483647)||(!n&&sign))throw Error("invalid compact magnitude");
    return sign?-n:n;
  };
  return {take,byte,compact,pos:()=>p,left:()=>end-p};
}
function decodeMatrix(raw,names){
  const parse=bytes=>readMaterialProperties(bytes,names,{offset:0,size:bytes.length},{allowMatrix:false});
  try{
    const r=parse(raw),planes={};
    if(r.nativeBytes!==0||r.tags.length!==4)throw Error("matrix extent");
    for(const t of r.tags){
      if(!["XPlane","YPlane","ZPlane","WPlane"].includes(t.name)||Object.hasOwn(planes,t.name)||t.type!==10||t.structName!=="Plane"||t.index!==null)throw Error("matrix plane");
      const inner=parse(Buffer.from(t.rawHex,"hex")),components={};
      if(inner.nativeBytes!==0||inner.tags.length!==4)throw Error("plane extent");
      for(const field of inner.tags){
        if(!["X","Y","Z","W"].includes(field.name)||Object.hasOwn(components,field.name)||field.type!==4||field.index!==null||field.decoded.kind!=="number")throw Error("plane component");
        components[field.name]=field.decoded.value;
      }
      planes[t.name]={X:components.X,Y:components.Y,Z:components.Z,W:components.W};
    }
    return {kind:"matrix",planes:{XPlane:planes.XPlane,YPlane:planes.YPlane,ZPlane:planes.ZPlane,WPlane:planes.WPlane},semantics:"source-components-only"};
  }catch{return {kind:"unsupported",reason:"unverified Matrix layout"};}
}
function decodePayload(raw,type,structName,names,allowMatrix){
  const c=cursor(raw,0,raw.length);
  const number=n=>Number.isFinite(n)?{kind:"number",value:n}:{kind:"unsupported",reason:"nonfinite number"};
  switch(type){
    case 1: if(raw.length===1)return {kind:"byte",value:raw[0]};break;
    case 2: if(raw.length===4)return number(raw.readInt32LE());break;
    case 4: if(raw.length===4)return number(raw.readFloatLE());break;
    case 5: {
      const ref=c.compact();if(c.left())throw Error("object reference payload size mismatch");
      return {kind:"object",ref};
    }
    case 6: {
      const index=c.compact();if(c.left()||typeof names[index]!=="string")throw Error("invalid name property");
      return {kind:"name",index,value:names[index]};
    }
    case 10:
      if(structName==="Matrix"&&allowMatrix)return decodeMatrix(raw,names);
      if(structName==="Color"&&raw.length===4)return {kind:"color",b:raw[0],g:raw[1],r:raw[2],a:raw[3]};
      if(structName!=="Vector"&&structName!=="Rotator")break;
      // fall through to fixed-width vector/rotator layout
    case 11:
    case 12:
      if(raw.length===12){
        const rot=type===12||structName==="Rotator";
        const v=[0,4,8].map(i=>rot?raw.readInt32LE(i):raw.readFloatLE(i));
        if(v.every(Number.isFinite))return {kind:rot?"rotator":"vector",value:v};
        return {kind:"unsupported",reason:"nonfinite vector"};
      }break;
  }
  return {kind:"unsupported",reason:"unverified property layout"};
}
export function readMaterialProperties(data,names,exp,{allowMatrix=true}={}){
  const c=cursor(data,exp.offset,exp.offset+exp.size),tags=[];
  const name=()=>{const i=c.compact();if(typeof names[i]!=="string")throw Error("invalid tag name");return names[i];};
  for(let i=0;i<MAX_TAGS;i++){
    const start=c.pos();
    if(start-exp.offset>MAX_TOTAL_BYTES)throw Error("property block limit");
    const k=name();
    if(k==="None")return {tags,tagBytes:c.pos()-exp.offset,nativeBytes:c.left(),defaultsStatus:"not-decoded"};
    const info=c.byte(),type=info&15,code=(info>>4)&7,flag=!!(info&128);
    const structName=type===10?name():null;
    let index=null,decoded,raw;
    if(type===3){
      if(code===5){if(c.byte()!==0)throw Error("unsupported bool extended size");}
      else if(code>5)throw Error("unsupported bool size code");
      raw=Buffer.alloc(0);decoded={kind:"boolean",value:flag};
    }else{
      const size=code<5?[1,2,4,12,16][code]:code===5?c.byte():code===6?c.take(2).readUInt16LE():c.take(4).readInt32LE();
      if(flag){index=c.byte();if(index>=128)throw Error("unsupported extended property index");}
      if(size<0||size>MAX_TAG_BYTES||c.pos()+size-exp.offset>MAX_TOTAL_BYTES)throw Error("property size limit");
      raw=c.take(size);decoded=decodePayload(raw,type,structName,names,allowMatrix);
    }
    tags.push({name:k,type,info,index,structName,offset:start-exp.offset,rawHex:raw.toString("hex"),decoded});
  }
  throw Error("property tag count limit");
}
