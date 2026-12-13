// Observed Salvation 123/37 UPolys layout. Offline, read-only.
export function decodePolys(pkg, exp) {
  if (pkg.version !== 123 || pkg.license !== 37) throw new Error("Unsupported UPolys package version");
  const start = exp.dataOffset, end = start + exp.size;
  if (!Number.isSafeInteger(start) || !Number.isSafeInteger(exp.size) || start < 0 || exp.size < 0 || end > pkg.data.length) throw new Error("Invalid export range");
  const data = pkg.data;
  let p = start;
  function need(n) { if (p + n > end) throw new Error("Truncated UPolys"); }
  function byte() { need(1); return data[p++]; }
  function int() { need(4); const v=data.readInt32LE(p); p+=4; return v; }
  function float() { need(4); const v=data.readFloatLE(p); p+=4; if (!Number.isFinite(v)) throw new Error("Nonfinite FPoly"); return v; }
  function compact() {
    const first=byte(); let v=first&63, more=first&64;
    for(let i=1;more;i++) {
      if(i>4) throw new Error("Invalid compact index");
      const b=byte();
      if(i===4 && b>16) throw new Error("Compact overflow");
      v+=(b&(i===4?31:127))*2**(6+7*(i-1));
      more=i<4 && (b&128);
    }
    if(v>2147483647 && !(first&128 && v===2147483648)) throw new Error("Compact overflow");
    return first&128 ? -v : v;
  }
  const vec=()=>[float(),float(),float()];
  if(pkg.names[compact()]!=="None") throw new Error("Unsupported UPolys properties");
  const count=int(), duplicate=int();
  if(count<0 || count!==duplicate || count>Math.floor((end-p)/62)) throw new Error("Invalid polygon count");
  const polygons=[];
  for(let i=0;i<count;i++) {
    const n=compact();
    if(n<3 || n>Math.floor((end-p-65)/12)) throw new Error("Invalid vertex count");
    const base=vec(), normal=vec(), textureU=vec(), textureV=vec();
    const vertices=Array.from({length:n},vec);
    const flags=int()>>>0;
    const indexes=Array.from({length:5},compact);
    const tailFloat=float(), tailInt=int();
    polygons.push({base,normal,textureU,textureV,vertices,flags,indexes,materialRef:indexes[1],tailFloat,tailInt});
  }
  if(p!==end) throw new Error("Unexpected UPolys trailing bytes");
  return polygons;
}
