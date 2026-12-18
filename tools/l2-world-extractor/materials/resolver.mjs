// Resolve signed refs without silently converting missing/ambiguous objects into null.
const key=s=>s.toLowerCase();
import { createClassIndex } from "./classes.mjs";
export function createResolver(packages,classIndex=createClassIndex(packages)){
  const byFile=new Map(),byPath=new Map(),byPackage=new Map();
  const add=(m,k,v)=>{const a=m.get(k)||[];a.push(v);m.set(k,a);};
  for(const p of packages){
    byFile.set(p.file,p);add(byPackage,key(p.package),p);
    for(const e of p.exports)if(e.path)add(byPath,key(e.path),{p,e});
  }
  const target=(p,e)=>({file:p.file,packageHash:p.sha256,ref:e.ref,path:e.path,classPath:e.classPath});
  return function resolve(file,ref){
    const p=byFile.get(file);
    if(!p||!Number.isInteger(ref))return {status:"invalid",ref};
    if(ref===0)return {status:"null",ref};
    if(ref>0){
      const e=p.exports[ref-1];
      return e&&e.path?{status:"local",ref,target:target(p,e)}:{status:"invalid",ref};
    }
    const imp=p.imports[-ref-1];
    if(!imp||!imp.path)return {status:"invalid",ref};
    const root=imp.path.split(".")[0],matches=byPackage.get(key(root))||[];
    if(matches.length>1)return {status:"ambiguous-package",ref,path:imp.path};
    if(imp.outer===0&&key(imp.className)==="package")return {status:matches.length?"package":"missing-package",ref,path:imp.path};
    const candidates=byPath.get(key(imp.path))||[];
    if(!candidates.length)return {status:matches.length?"missing-object":"missing-package",ref,path:imp.path};
    if(candidates.length!==1)return {status:"ambiguous-object",ref,path:imp.path,candidates:candidates.map(x=>target(x.p,x.e))};
    const {p:owner,e}=candidates[0],expected=imp.classPackage+"."+imp.className;
    const compatibility=classIndex.isA(e.classPath,expected);
    if(!["exact","derived"].includes(compatibility))return {status:"class-mismatch",compatibility,ref,path:imp.path,expected,target:target(owner,e)};
    return {status:"external",compatibility,ref,target:target(owner,e)};
  };
}
