// Class and property declarations from package tables, without native defaults assumptions.
const fold=s=>s.toLowerCase();
const cmp=(a,b)=>a<b?-1:a>b?1:0;
const add=(m,k,v)=>{const a=m.get(k)||[];a.push(v);m.set(k,a);};
export function createClassIndex(packages){
  const classes=new Map(),packageNames=new Map(),declarations=new Map(),cache=new Map();
  for(const p of packages){
    add(packageNames,fold(p.package),p);
    for(const e of p.exports){
      if(e.path&&e.classRef===0)add(classes,fold(e.path),{p,e});
      if(e.outer>0&&/^Core\.[A-Za-z]+Property$/i.test(e.classPath||"")){
        const owner=p.exports[e.outer-1];
        if(owner?.classRef===0&&owner.path)add(declarations,JSON.stringify([p.file,owner.ref,fold(e.name)]),{p,e});
      }
    }
  }
  function lookup(id){
    if(!id)return {status:"invalid-class"};
    const pkg=packageNames.get(fold(id.split(".")[0]))||[];
    if(pkg.length>1)return {status:"ambiguous-package",at:id};
    const a=classes.get(fold(id))||[];
    if(a.length>1)return {status:"ambiguous-class",at:id};
    if(!a.length)return {status:pkg.length?"missing-class":"missing-package",at:id};
    return {status:"found",...a[0]};
  }
  function ancestry(id){
    if(!id)return {chain:[],status:"invalid-class"};
    const k=fold(id);
    if(cache.has(k))return cache.get(k);
    const chain=[],seen=new Set();let next=id,result;
    while(next){
      const n=fold(next);
      if(seen.has(n)||chain.length>=128){result={chain,status:seen.has(n)?"cycle":"depth-limit",at:next};break;}
      seen.add(n);
      // Root identity is part of the observed object-table contract, not a default value.
      if(n==="core.object"||n==="core.class"){chain.push(next);result={chain,status:"root"};break;}
      const found=lookup(next);
      if(found.status!=="found"){result={chain,status:found.status,at:next};break;}
      chain.push(found.e.path);
      if(!found.e.superPath){result={chain,status:"no-super",at:found.e.path};break;}
      next=found.e.superPath;
    }
    cache.set(k,result);return result;
  }
  function isA(actual,expected){
    if(!actual||!expected)return "unknown";
    if(fold(actual)===fold(expected))return "exact";
    const a=ancestry(actual);
    if(a.chain.some(x=>fold(x)===fold(expected)))return "derived";
    return a.status==="root"?"incompatible":"unknown";
  }
  function materialClass(id){
    // Retain original material-root rule even when Engine class metadata is missing.
    if(id&&fold(id)==="engine.material")return {kind:"material",status:"material-root"};
    const a=ancestry(id);
    if(a.chain.some(x=>fold(x)==="engine.material")||fold(a.at||"")==="engine.material")return {kind:"material",status:"material-root"};
    return {kind:a.status==="root"?"other":"unknown",status:a.status,at:a.at??null};
  }
  function property(id,name){
    const a=ancestry(id);
    for(const cls of a.chain){
      const c=lookup(cls);
      if(c.status!=="found")continue;
      const candidates=declarations.get(JSON.stringify([c.p.file,c.e.ref,fold(name)]))||[];
      if(candidates.length>1)return {status:"ambiguous-property",owner:cls};
      if(candidates.length===1){
        const {p,e}=candidates[0];
        return {status:"declared",owner:cls,path:e.path,propertyClass:e.classPath,source:{file:p.file,packageSha256:p.sha256,ref:e.ref,offset:e.offset,size:e.size}};
      }
    }
    return {status:a.status==="root"?"undeclared":"unknown-inheritance",at:a.at??null};
  }
  return {lookup,ancestry,isA,materialClass,property};
}
const tagTypes=new Map([["core.byteproperty",[1]],["core.intproperty",[2]],["core.boolproperty",[3]],["core.floatproperty",[4]],["core.objectproperty",[5]],["core.nameproperty",[6]],["core.structproperty",[10,11,12]]]);
export function propertyTagStatus(declaration,type){
  if(declaration.status!=="declared")return declaration.status;
  const allowed=tagTypes.get(fold(declaration.propertyClass));
  return allowed?allowed.includes(type)?"type-matched":"type-mismatch":"type-unverified";
}
export function auditPropertyDeclarations(report,index){
  const counts={},issues={},examples=[];
  const bump=(o,k)=>{if(!Object.hasOwn(o,k))Object.defineProperty(o,k,{value:0,writable:true,enumerable:true});o[k]++;};
  for(const p of report.packages)for(const m of p.materials)for(const t of m.properties?.tags||[]){
    const declaration=index.property(m.classPath,t.name);
    const status=propertyTagStatus(declaration,t.type);
    t.declaration={...declaration,tagStatus:status};
    bump(counts,status);
    if(status!=="type-matched"){
      bump(issues,m.classPath+"."+t.name+" ("+status+")");
      if(examples.length<12)examples.push({path:m.path,tag:t.name,type:t.type,declaration});
    }
  }
  return {counts,issues:Object.entries(issues).sort((a,b)=>b[1]-a[1]||cmp(a[0],b[0])).map(([name,count])=>({name,count})),examples};
}

// Package-table imports typed as Material or one of its proven descendants.
export function auditMaterialImports(report,classIndex,resolve){
  const summary={materialImports:0,status:{},missingRoots:[],unknownClassImports:0,bySourceKind:{}};
  const missing=new Map();
  for(const p of report.packages)for(const imp of p.imports){
    const classification=classIndex.materialClass(imp.classPackage+"."+imp.className);
    if(classification.kind==="unknown"){summary.unknownClassImports++;continue;}
    if(classification.kind!=="material")continue;
    summary.materialImports++;
    const ext=p.file.split(".").at(-1).toLowerCase();
    const sourceKind=ext==="unr"?"world-map":ext==="usx"?"static-mesh":ext==="ukx"||ext==="uix"?"character":ext==="utx"?"texture-package":"script-package";
    const group=summary.bySourceKind[sourceKind]??={imports:0,resolved:0,unresolved:0,missingRoots:{}};
    group.imports++;
    const r=resolve(p.file,imp.ref);
    imp.materialReference=r;
    summary.status[r.status]=(summary.status[r.status]||0)+1;
    if(!["local","external","null"].includes(r.status)){
      group.unresolved++;
      const root=imp.path?.split(".")[0]??"(invalid)";
      const kRoot=root.toLowerCase();
      if(!Object.hasOwn(group.missingRoots,kRoot))Object.defineProperty(group.missingRoots,kRoot,{value:0,writable:true,enumerable:true});
      group.missingRoots[kRoot]++;
      const k=root.toLowerCase(),entry=missing.get(k)||{package:root,count:0,examples:[]};
      entry.count++;
      if(entry.examples.length<3)entry.examples.push({from:p.file,path:imp.path,status:r.status});
      missing.set(k,entry);
    }else group.resolved++;
  }
  summary.missingRoots=[...missing.values()].sort((a,b)=>b.count-a.count||cmp(a.package,b.package));
  return summary;
}
