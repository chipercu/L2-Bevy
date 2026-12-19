// Observed myLevel prefix in Salvation 123/37. Remaining native data is not decoded.
export function readLevelOrder(pkg, ref) {
  if (pkg.version !== 123 || pkg.license !== 37) throw new Error("Unsupported Level version");
  return readLevelActors(pkg,ref);
}

// The two actor arrays are also present in 17_23 (123/23). This does not
// establish support for that version in the BSP importer.
export function readLevelActors(pkg,ref) {
  if(pkg.version!==123 || ![23,37].includes(pkg.license))throw Error("Unsupported actor array version");
  const exp = pkg.exports[ref - 1];
  if (!Number.isInteger(ref) || ref <= 0 || !exp || pkg.objectName(exp.classRef).split(".").pop() !== "Level") throw new Error("Expected Level export");
  let p = exp.dataOffset;
  const end = p + exp.size;
  if (!Number.isSafeInteger(p) || !Number.isSafeInteger(exp.size) || p < 0 || exp.size < 0 || end > pkg.data.length) throw new Error("Invalid Level range");
  const need = n => { if (p+n > end) throw new Error("Truncated Level"); };
  const byte = () => { need(1); return pkg.data[p++]; };
  const int = () => { need(4); const v=pkg.data.readInt32LE(p); p+=4; return v; };
  function compact() {
    const first=byte(); let v=first&63, more=first&64;
    for(let i=1;more;i++) {
      if(i>4) throw new Error("Invalid compact index");
      const b=byte();
      if(i===4 && b>15) throw new Error("Compact overflow");
      v+=(b&127)*2**(6+7*(i-1));
      more=i<4 && (b&128);
    }
    return first&128 ? -v : v;
  }
  if(pkg.names[compact()] !== "None") throw new Error("Unsupported Level properties");
  function array() {
    const count=int(), duplicate=int();
    if(count<0 || count!==duplicate || count>end-p) throw new Error("Invalid Level array count");
    return Array.from({length:count},()=>{
      const r=compact();
      if(r<=0 || !pkg.exports[r-1]) throw new Error("Invalid Level actor reference");
      return r;
    });
  }
  const ambientRefs=array(), actorRefs=array();
  const brushRefs=actorRefs.filter(r=>pkg.objectName(pkg.exports[r-1].classRef).split(".").pop()==="Brush");
  if(new Set(brushRefs).size!==brushRefs.length) throw new Error("Duplicate Brush in Level order");
  return {levelRef:ref, ambientRefs, actorRefs, brushRefs, nativeBytesRemaining:end-p};
}
