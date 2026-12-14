// Metadata only: bounded tagged properties + known texture native layouts.
function cursor(data, start, end) {
  let pos = start;
  if (!Number.isSafeInteger(start) || !Number.isSafeInteger(end) || start < 0 || end < start || end > data.length) throw Error("invalid object extent");
  const take = n => {
    if (!Number.isSafeInteger(n) || n < 0 || n > end - pos) throw Error("truncated texture data");
    const result = data.subarray(pos, pos+n); pos += n; return result;
  };
  const byte = () => take(1)[0];
  const int = () => take(4).readInt32LE();
  const compact = () => {
    let b=byte(), value=b&63;const sign=b&128;
    if (b&64) for(let i=0;i<4;i++){
      b=byte();
      if(i===3 && (b&224)) throw Error("compact overflow");
      value+=(b&(i===3?31:127))*2**(6+i*7);
      if(!(b&128)||i===3)break;
    }
    if(value>(sign?2147483648:2147483647))throw Error("compact overflow");
    return sign?-value:value;
  };
  return {take,byte,int,compact,position:()=>pos,remaining:()=>end-pos};
}

export function readTextureMetadata(data, names, exp, version, license) {
  const c=cursor(data,exp.offset,exp.offset+exp.size);
  const name=()=>{const n=names[c.compact()];if(typeof n!=="string")throw Error("invalid tag name");return n;};
  const tags={};let terminated=false;
  for(let i=0;i<4096;i++){
    const k=name();if(k==="None"){terminated=true;break;}
    const info=c.byte(),type=info&15,code=(info>>4)&7,flag=!!(info&128);
    if(type===10)name();
    if(type===3){
      // Bool value lives in bit 7; there is no value payload.
      // A zero-size extended tag is another representation of no payload.
      // Accept only an explicitly serialized zero length; no heuristic skip.
      if(code===5){
        const size=c.byte();
        if(size!==0)throw Error("unsupported bool extended size "+size+" ("+k+")");
      }else if(code>5)throw Error("unsupported bool size code "+code+" ("+k+")");
      if(["bMasked","bAlphaTexture","bTwoSided","bGammaCorrection"].includes(k)){
        if(Object.hasOwn(tags,k))throw Error("duplicate texture tag "+k);
        tags[k]=flag;
      }
      continue;
    }
    const size=code<5?[1,2,4,12,16][code]:code===5?c.byte():code===6?c.take(2).readUInt16LE():c.int();
    if(flag){
      // Original GL_CV_LOD_T: InternalTime tag 0xa2, index byte 1.
      // Longer index encodings are not established by this fixture.
      const index=c.byte();
      if(index>=128)throw Error("unsupported extended texture property index");
      if(["Format","USize","VSize"].includes(k))throw Error("unexpected indexed scalar texture tag "+k);
    }
    const bytes=c.take(size);
    if(["Format","USize","VSize"].includes(k)){
      if(Object.hasOwn(tags,k))throw Error("duplicate texture tag "+k);
      if(k==="Format"){
        if(type!==1||size!==1)throw Error("unsupported Format tag");
        tags[k]=bytes[0];
      }else{
        if(type!==2||size!==4)throw Error("unsupported dimension tag");
        tags[k]=bytes.readInt32LE();
      }
    }
  }
  if(!terminated)throw Error("tag limit");
  // Native layout matches the existing texture exporter, not a general UE serializer.
  const string=()=>{
    const len=c.compact(),n=len<0?-len*2:len;
    if(n>65536)throw Error("texture service string limit");
    c.take(n);
  };
  if(license!==0){
    if(![123,125,131,132].includes(version))throw Error("unsupported texture serialization "+version+"/"+license);
    c.take(version>=131?92:36);
    const count=c.compact();if(count<0||count>64)throw Error("invalid texture service block");
    for(let i=0;i<count;i++){string();const n=c.byte();for(let j=0;j<n;j++)string();}
    string();c.int();
  }
  const count=c.compact();if(count<1||count>16)throw Error("invalid mip count");
  const mips=[];
  for(let i=0;i<count;i++){
    const stop=c.int(),size=c.compact();
    if(size<1||stop!==c.position()+size)throw Error("invalid mip extent");
    c.take(size);
    const width=c.int(),height=c.int();c.take(2);
    if(width<1||height<1||width>8192||height>8192)throw Error("invalid mip dimensions");
    const previous=mips.at(-1);
    if(previous&&(width!==Math.max(1,previous.width>>1)||height!==Math.max(1,previous.height>>1)))throw Error("mip chain dimension mismatch");
    const f=tags.Format;
    const expected=[3,7,8].includes(f)?Math.ceil(width/4)*Math.ceil(height/4)*(f===3?8:16):
      [0,5,10].includes(f)?width*height*(f===10?2:f===5?4:1):null;
    if(expected!==null&&size!==expected)throw Error("mip byte count mismatch");
    mips.push({width,height,bytes:size});
  }
  if(c.remaining()!==0)throw Error("unparsed texture tail");
  if((tags.USize!==undefined&&tags.USize!==mips[0].width)||(tags.VSize!==undefined&&tags.VSize!==mips[0].height))throw Error("tag/mip dimension mismatch");
  return {tags,format:tags.Format??null,formatSizeChecked:[0,3,5,7,8,10].includes(tags.Format),mips};
}
