import fs from "node:fs";
import path from "node:path";
import {fileURLToPath,pathToFileURL} from "node:url";
import {createHash,randomUUID} from "node:crypto";
import {scanPackage} from "./materials/package-tables.mjs";
import {geometry} from "./usx-geometry.mjs";
import {loadInventory} from "./static-mesh.mjs";

const hash=data=>createHash("sha256").update(data).digest("hex");
const padded=n=>Math.ceil(n/4)*4;

// One mesh, shared attribute accessors and a primitive per nonempty section.
// The source faces have clockwise front sides. Swapping Y/Z changes winding
// once, so the resulting glTF front sides are CCW without another index flip.
export function glb(g,source){
  const n=g.count;
  const bin=Buffer.alloc(32*n+padded(2*g.indexCount));
  const min=[Infinity,Infinity,Infinity],max=min.map(x=>-x);
  for(let i=0;i<n;i++){
    const p=g.position(i),normal=g.normal(i),len=Math.hypot(...normal);
    for(const [k,j] of [0,2,1].entries()){
      const x=Math.fround(p[j]/100);
      min[k]=Math.min(min[k],x);max[k]=Math.max(max[k],x);
      bin.writeFloatLE(x,i*12+k*4);
      // glTF requires unit normals. Preserve the source exception in extras.
      bin.writeFloatLE(len?normal[j]/len:Number(k===1),12*n+i*12+k*4);
    }
  }
  g.uv.copy(bin,24*n);
  g.indices.copy(bin,32*n);
  const bufferViews=[0,12*n,24*n,32*n].map((byteOffset,i)=>({
    buffer:0,byteOffset,byteLength:[12*n,12*n,8*n,2*g.indexCount][i],target:i===3?34963:34962
  }));
  const accessors=["VEC3","VEC3","VEC2"].map((type,bufferView)=>({type,bufferView,count:n,componentType:5126}));
  Object.assign(accessors[0],{min,max});
  const materials=[],primitives=[];
  for(const s of g.sections){
    if(!s.faces)continue;
    const indices=accessors.push({bufferView:3,byteOffset:2*s.first,count:s.faces*3,componentType:5123,type:"SCALAR"})-1;
    const material=materials.push({name:s.material.path||"Slot "+s.slot,doubleSided:true,
      pbrMetallicRoughness:{baseColorFactor:[0.56,0.58,0.6,1],metallicFactor:0,roughnessFactor:0.8}})-1;
    primitives.push({attributes:{POSITION:0,NORMAL:1,TEXCOORD_0:2},indices,material,extras:{sourceSlot:s.slot}});
  }
  const doc={asset:{version:"2.0",generator:"L2-Bevy Static Mesh 1"},scene:0,scenes:[{nodes:[0]}],
    nodes:[{name:source.path,mesh:0}],meshes:[{name:source.path,primitives,
      extras:{source,sections:g.sections,zeroNormals:g.zeroNormals,renderEnd:g.renderEnd,opaqueBytes:g.opaqueBytes}}],
    buffers:[{byteLength:bin.length}],bufferViews,accessors,materials};
  const json=Buffer.from(JSON.stringify(doc)),size=padded(json.length);
  const header=Buffer.alloc(20+size+8,32);
  header.write("glTF");header.writeUInt32LE(2,4);header.writeUInt32LE(header.length+bin.length,8);
  header.writeUInt32LE(size,12);header.write("JSON",16);json.copy(header,20);
  header.writeUInt32LE(bin.length,20+size);header.write("BIN\0",24+size);
  return Buffer.concat([header,bin]);
}

export function compileModels(root,dir=path.join(root,"data","static-mesh"),client=undefined){
  const sources=new Map();
  const inventory=loadInventory(root,sources,client);
  const targets=new Map();
  for(const r of inventory.regions)for(const m of r.models){
    if(m.status!=="external")continue;
    const t=m.target;
    targets.set(t.packageHash+"-"+t.ref,t);
  }
  const models=[],errors=[],warnings=[...inventory.warnings];
  fs.mkdirSync(dir,{recursive:true});
  for(const [sha,file] of sources){
    const selected=[...targets.values()].filter(t=>t.packageHash===sha);
    if(!selected.length)continue;
    let raw;
    const pkg=scanPackage(fs.readFileSync(file),path.basename(file),{textureMetadata:false,onPackage:r=>raw=r});
    if(pkg.sha256!==sha)throw Error("USX changed during export");
    for(const t of selected){
      const e=pkg.exports[t.ref-1];
      let g;
      try{g=geometry(pkg,raw,e);}
      catch(err){errors.push({path:t.path,error:err.message});continue;}
      const bytes=glb(g,t),digest=hash(bytes);
      const dest=path.join(dir,digest+".glb");
      if(!fs.existsSync(dest))fs.writeFileSync(dest,bytes,{flag:"wx"});
      if(hash(fs.readFileSync(dest))!==digest)throw Error("GLB verification failed");
      models.push({...t,digest,vertices:g.count,triangles:g.indexCount/3,bytes:bytes.length});
      if(g.zeroNormals.length)warnings.push(t.path+" · нулевые нормали на вырожденных гранях "+g.zeroNormals.length);
    }
  }
  const unlinked=inventory.regions.reduce((sum,r)=>sum+r.summary.actors-r.summary.resolved,0);
  const catalog={schema:1,models,errors,warnings,unlinked};
  if(!models.length)throw Error("Нет доступных моделей для экспорта. Проверьте USX");
  const temp=path.join(dir,randomUUID()+".tmp");
  fs.writeFileSync(temp,JSON.stringify(catalog,null,2),{flag:"wx"});
  fs.renameSync(temp,path.join(dir,"catalog.json"));
  return catalog;
}

if(process.argv[1]&&pathToFileURL(process.argv[1]).href===import.meta.url){
  const root=fileURLToPath(new URL("../../",import.meta.url));
  const report=compileModels(root,undefined,process.env.L2_EDITOR_IMPORT_ROOT||undefined);
  console.log("GLB · "+report.models.length+"   Треугольников · "+report.models.reduce((n,m)=>n+m.triangles,0)+
    "   Без привязки · "+report.unlinked+"   Ошибок · "+report.errors.length);
  for(const warning of report.warnings)console.warn(warning);
  for(const e of report.errors)console.warn(e.path,e.error);
  if(report.errors.length)process.exitCode=1;
}
