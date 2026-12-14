// Candidate 123/37 Brush frame and bounded tagged-property reader.
export function readBrushTags(pkg,exp){
 if(pkg.version!==123||pkg.license!==37)throw new Error("Unsupported Brush version");
 let p=exp.dataOffset;const end=p+exp.size;
 if(!Number.isSafeInteger(p)||!Number.isSafeInteger(exp.size)||p<0||exp.size<=0||end>pkg.data.length)throw new Error("Invalid Brush range");
 const take=n=>{if(!Number.isSafeInteger(n)||n<0||n>end-p)throw new Error("Truncated Brush tag");const b=pkg.data.subarray(p,p+n);p+=n;return b;};
 const byte=()=>take(1)[0];
 function compact(){const first=byte();let v=first&63,more=first&64;for(let i=1;more;i++){if(i>4)throw new Error("Compact overflow");const b=byte();if(i===4&&b>16)throw new Error("Compact overflow");v+=(b&(i===4?31:127))*2**(6+7*(i-1));more=i<4&&(b&128);}if(v>2147483647&&!(first&128&&v===2147483648))throw new Error("Compact overflow");return first&128?-v:v;}
 const name=()=>{const n=pkg.names[compact()];if(typeof n!=="string")throw new Error("Invalid name index");return n;};
 const frameStart=p;compact();compact();take(12);compact();
 const frameHex=pkg.data.subarray(frameStart,p).toString("hex"),tags=[];
 for(let i=0;i<4096;i++){
 const key=name();if(key==="None"){if(p!==end)throw new Error("Unexpected Brush trailing bytes");return {frameHex,tags,nativeBytesRemaining:0};}
 const info=byte(),type=info&15,code=(info>>4)&7,array=!!(info&128);
 const structName=type===10?name():null;
 const size=code<5?[1,2,4,12,16][code]:code===5?byte():code===6?take(2).readUInt16LE():take(4).readInt32LE();
 if(array&&type!==3)throw new Error("Unsupported indexed Brush property");
 const start=p;let raw;try{raw=take(size);}catch(e){throw new Error(`${key} info=0x${info.toString(16)} offset=${start-exp.dataOffset} size=${size}: ${e.message}`);}let objectRef=null;

 if(type===5){p=start;objectRef=compact();if(p!==start+size)throw new Error("Object reference size mismatch");if(objectRef>pkg.exports.length||objectRef< -pkg.imports.length)throw new Error("Object reference out of range");}
 tags.push({name:key,type,structName,rawHex:raw.toString("hex"),objectRef,...(type===3?{boolean:array,sizeCode:code}:{})});
 }
 throw new Error("Brush tag limit");
}
