// Strict candidate nested Scale structure for Salvation 123/37.
export function decodeScale(pkg,tag){
 if(pkg.version!==123||pkg.license!==37||tag.type!==10||tag.structName!=="Scale")throw new Error("Unsupported Scale tag");
 const b=Buffer.from(tag.rawHex,"hex");let p=0;
 const take=n=>{if(p+n>b.length)throw new Error("Truncated Scale");const x=b.subarray(p,p+n);p+=n;return x;};
 const byte=()=>take(1)[0];
 function name(){const f=byte();let v=f&63,m=f&64;for(let i=1;m;i++){if(i>4)throw new Error("Scale name overflow");const x=byte();if(i===4&&x>15)throw new Error("Scale name overflow");v+=(x&127)*2**(6+7*(i-1));m=i<4&&(x&128);}if(f&128||typeof pkg.names[v]!=="string")throw new Error("Invalid Scale name");return pkg.names[v];}
 const expect=(n,info)=>{if(name()!==n||byte()!==info)throw new Error("Unexpected Scale field "+n);};
 expect("Scale",0x3a);const vectorStruct=name();if(vectorStruct!=="Vector")throw new Error("Expected Vector");
 const v=take(12),scale=[0,4,8].map(i=>v.readFloatLE(i));
 expect("SheerRate",0x24);const shearRate=take(4).readFloatLE();
 expect("SheerAxis",1);const shearAxis=byte();
 if(name()!=="None"||p!==b.length||![...scale,shearRate].every(Number.isFinite))throw new Error("Invalid Scale payload");
 return {scale,shearRate,shearAxis};
}
export function explicitTransform(pkg,tags){
 const one=n=>{const a=tags.filter(t=>t.name===n);if(a.length>1)throw new Error("Duplicate "+n);return a[0];};
 const vec=n=>{const t=one(n);if(!t)return null;const b=Buffer.from(t.rawHex,"hex");if(b.length!==12||!(t.type===11||t.type===10&&t.structName==="Vector"))throw new Error("Invalid "+n);const v=[0,4,8].map(i=>b.readFloatLE(i));if(!v.every(Number.isFinite))throw new Error("Nonfinite "+n);return v;};
 const scale=n=>{const t=one(n);return t?decodeScale(pkg,t):null;};
 return {location:vec("Location"),prePivot:vec("PrePivot"),mainScale:scale("MainScale"),postScale:scale("PostScale"),rotation:one("Rotation")??null,rawCsg:one("CsgOper")??null,verified:false};
}
