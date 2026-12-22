import {zstdDecompressSync} from "node:zlib";
import {openPackage} from "./legacy/unreal-package.mjs";
import {readTexture,rgba} from "./textures.mjs";
import {clientRoot,clientFile} from "../../scripts/client-sources.mjs";
import test from "node:test";
import assert from "node:assert/strict";
import {createHash} from "node:crypto";
import fs from "node:fs";
import path from "node:path";
import os from "node:os";
import {scanPackage} from "./materials/package-tables.mjs";
import {readMaterialProperties} from "./materials/properties.mjs";
import {geometry} from "./usx-geometry.mjs";
function scanMap(source,file){
  const p=scanPackage(source,file,{textureMetadata:false});
  const data=JSON.parse(runIndex(".",["--scan-map",file],null,"UNR",64));
  assert.equal(data.map.sha256,p.sha256);
  return {p,actors:data.actors};
}
// The scratch workspace is owned by this trial. Keep the editor source check
// in the same native entry point as the regional import.
export function compilePackage(root,workspace,client,group){
  if(clientRoot(root)!==client)throw Error("Источник изменился");
  const settings=path.join(workspace,".local/editor-settings.ini");
  fs.mkdirSync(path.dirname(settings),{recursive:true});
  fs.writeFileSync(settings,"[sources]\nroot="+client+"\n",{flag:"wx"});
  try{
    const files=group.map(({file,hash,bytes,mesh})=>({file,hash,bytes,mesh}));
    const result=spawnSync(path.resolve(root,".local/editor-tools/asset-index.exe"),["--trial-usx"],{
      cwd:workspace,env:{...process.env,L2_EDITOR_IMPORT_ROOT:client},windowsHide:true,
      input:JSON.stringify(files),encoding:"utf8",maxBuffer:8*1024*1024,timeout:180000
    });
    if(result.error)throw result.error;
    if(result.status!==0)throw Error(result.stderr.trim()||"Ошибка пробного импорта USX");
    return JSON.parse(result.stdout);
  }finally{fs.unlinkSync(settings);}
}
import {spawnSync} from "node:child_process";
function compileModels(root,workspace){
  const client=clientRoot(root);
  const settings=path.join(workspace,".local/editor-settings.ini");
  fs.mkdirSync(path.dirname(settings),{recursive:true});
  fs.writeFileSync(settings,"[sources]\nroot="+client+"\n",{flag:"wx"});
  try{
    const result=spawnSync(path.resolve(root,".local/editor-tools/asset-index.exe"),["--import-usx"],{
      cwd:workspace,env:{...process.env,L2_EDITOR_IMPORT_ROOT:client},windowsHide:true,encoding:"utf8",timeout:180000
    });
    if(result.error)throw result.error;
    assert.equal(result.status,0,result.stderr);
    return libraryCatalog(workspace);
  }finally{fs.unlinkSync(settings);}
}
const utf8=new TextDecoder("utf-8",{fatal:true});
const indexPath=root=>path.resolve(root,".local/editor-tools/asset-index.exe");

function runIndex(root,args,input,label,maxMiB,timeout=30000){
  const {status,stdout,stderr,error}=spawnSync(indexPath(root),args,{
    input,windowsHide:true,maxBuffer:maxMiB*1024*1024,timeout
  });
  if(error)throw error;
  if(status!==0)throw Error(label+" · "+stderr.toString("utf8").trim());
  return stdout;
}

// Bounded batches use one worker per package slice. The worker receives decoded
// bytes, a basename and source identities. It cannot choose output locations.
function* nativeMeshes(root,file,sha,data,selected){
  for(let start=0;start<selected.length;){
    let end=start,total=0;
    do{
      total+=selected[end].size;
      end++;
    }while(end<selected.length&&end-start<256&&total+selected[end].size<=32*1024*1024);
    const header=Buffer.alloc(8),refs=Buffer.alloc((end-start)*4);
    header.writeUInt32LE(data.length);
    header.writeUInt32LE(end-start,4);
    for(let i=start;i<end;i++)refs.writeInt32LE(selected[i].ref,4*(i-start));
    const stdout=runIndex(root,["--export-usx-report",file,sha],Buffer.concat([header,data,refs]),"USX · "+file,128,120000);
    let at=0;
    for(let i=start;i<end;i++){
      if(at+9>stdout.length)throw Error("Incomplete mesh response");
      const kind=stdout[at],size=stdout.readUInt32LE(at+1),n=stdout.readUInt32LE(at+5);
      at+=9;
      if(kind>2||size>65536||(kind===1&&size)||(kind===2&&!size)||
         !n||n>16*1024*1024||at+size+n>stdout.length)throw Error("Invalid mesh response size");
      const warnings=size?utf8.decode(stdout.subarray(at,at+size)).split("\n"):[];
      at+=size;
      const bytes=stdout.subarray(at,at+n);
      at+=n;
      if(kind===0){
        if(n<28||bytes.readUInt32LE(0)!==0x46546c67||bytes.readUInt32LE(8)!==n||bytes.readUInt32LE(12)>n-28)throw Error("Invalid GLB response");
        const doc=JSON.parse(bytes.toString("utf8",20,20+bytes.readUInt32LE(12)));
        const {source,sections,zeroNormals,faceNormals=[],partialUV=[],shortNormals=[]}=doc.meshes[0].extras;
        if(source.file!==file||source.packageHash!==sha||source.ref!==selected[i].ref||
           source.path!==selected[i].path||source.classPath!=="Engine.StaticMesh")throw Error("USX identity mismatch");
        yield {bytes,warnings,sections,zeroNormals,faceNormals,partialUV,shortNormals,vertices:doc.accessors[0].count,uvSets:doc.bufferViews.length-3,
          triangles:sections.reduce((sum,s)=>sum+s.faces,0)};
      }else{
        const reason=utf8.decode(bytes);
        if(!reason.startsWith("Invalid USX "))throw Error("Unexpected mesh response");
        yield {error:reason,excluded:kind===2,warnings};
      }
    }
    if(at!==stdout.length)throw Error("Trailing mesh data");
    start=end;
  }
}

// The inventory supplies ordered unique package hashes. Only integer source
// IDs, export references and row indices cross the worker boundary.
function planModels(root,sources,regions){
  const ids=new Map(),rows=regions.flatMap(r=>r.models);
  if(sources.size>65536||rows.length>1_000_000)throw Error("USX plan too large");
  for(const sha of sources.keys())ids.set(sha,ids.size+1);
  const input=Buffer.alloc(8+rows.length*8);
  input.writeUInt32LE(ids.size);
  input.writeUInt32LE(rows.length,4);
  rows.forEach((m,i)=>{
    if(m.status!=="external")return;
    const source=ids.get(m.target.packageHash);
    if(!source||!Number.isInteger(m.target.ref)||m.target.ref<1||m.target.ref>0x7fffffff)
      throw Error("Invalid USX inventory reference");
    input.writeUInt32LE(source,8+i*8);
    input.writeUInt32LE(m.target.ref,12+i*8);
  });
  const stdout=runIndex(root,["--plan-usx"],input,"USX plan",8);
  let at=0;
  const read=()=>{
    if(at+4>stdout.length)throw Error("Incomplete USX plan");
    at+=4;
    return stdout.readUInt32LE(at-4);
  };
  const groups=[];
  for(const [sha,file] of sources){
    const count=read();
    if(!count)continue;
    if(count>(stdout.length-at)/4)throw Error("Invalid USX plan size");
    const selected=[];
    for(let i=0;i<count;i++){
      const row=rows[read()];
      if(row?.status!=="external"||row.target.packageHash!==sha)throw Error("Invalid USX plan source");
      selected.push(row.target);
    }
    groups.push({sha,file,selected});
  }
  if(at!==stdout.length)throw Error("Trailing USX plan data");
  return groups;
}

// Inventory sizes give the normal path a single planning round trip.
// An empty export can only reduce retained bytes before the next boundary.
// Replay with actual empty results before committing that boundary.
function runGraphQueue(root,queue,encode,flush){
  if(!queue.length)return;
  if(queue.length>65536)throw Error("USX batch plan too large");
  const input=Buffer.alloc(4+queue.length*8);
  input.writeUInt32LE(queue.length);
  queue.forEach(({bytes,decoded},i)=>{
    input.writeUInt32LE(bytes,4+i*8);
    input.writeUInt32LE(decoded,8+i*8);
  });
  function plan(){
    const stdout=runIndex(root,["--plan-usx-batches"],input,"USX batches",1);
    if(stdout.length!==queue.length||stdout[0]||stdout.some(x=>x>1))
      throw Error("Invalid USX batch response");
    return stdout;
  }
  let starts=plan(),changed=false;
  for(let i=0;i<queue.length;i++){
    if(starts[i]&&changed){
      starts=plan();
      changed=false;
    }
    if(starts[i])flush();
    if(!encode(queue[i])){
      input.writeUInt32LE(0,8+i*8);
      changed=true;
    }
  }
  flush();
}


import {placementPacket} from "../../web/static-world.mjs";
import {shaderSurface} from "../../scripts/asset-batch.mjs";
import {batchFrames} from "../../scripts/asset-batch.mjs";
import {placementSnapshot,textureReader,syncTree} from "../../scripts/content-tree.mjs";
function nativeMaterials(root,workspace,client,args,progress=()=>{}){
  const settings=path.join(workspace,".local/editor-settings.ini");
  fs.mkdirSync(path.dirname(settings),{recursive:true});
  fs.writeFileSync(settings,"[sources]\nroot="+client+"\n",{flag:"wx"});
  try{
    const result=spawnSync(indexPath(root),args,{
      cwd:workspace,env:{...process.env,PATH:process.env.SystemRoot+"\\System32",L2_EDITOR_IMPORT_ROOT:client,L2_IMPORT_JSON:"1"},
      windowsHide:true,encoding:"utf8",timeout:180000,maxBuffer:256<<20
    });
    if(result.error)throw result.error;
    if(result.status!==0)throw Error(result.stderr);
    result.stderr.trim().split(/\r?\n/).forEach(progress);
    return JSON.parse(result.stdout);
  }finally{fs.unlinkSync(settings)}
}
function importSurfaces(root,workspace,client,revision,id){
  return nativeMaterials(root,workspace,client,["--model-materials",revision,id]).revision;
}
async function importBatch(root,workspace,client,revision,progress){
  return nativeMaterials(root,workspace,client,["--batch",revision],progress);
}
import {migrateLibrary,publishMeshes,rebuildLibrary} from "../../scripts/asset-batch.mjs";
import {publishCollection,libraryCatalog} from "../../scripts/content-tree.mjs";
import {groupPreview,previewPacket,preparedPacket} from "../../web/static-glb.mjs";

// Frozen JS reference for native exporter parity tests.
const padded=n=>Math.ceil(n/4)*4;

// One mesh, shared attribute accessors and a primitive per nonempty section.
// The source faces have clockwise front sides. Swapping Y/Z changes winding
// once, so the resulting glTF front sides are CCW without another index flip.
function glb(g,source){
  const n=g.count;
  const start=32*n+padded(2*g.indexCount),extra=g.additional??[];
  const bin=Buffer.alloc(start+8*n*extra.length);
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
  const attributes={POSITION:0,NORMAL:1,TEXCOORD_0:2};
  extra.forEach((data,i)=>{
    const byteOffset=start+i*8*n;
    data.copy(bin,byteOffset);
    const bufferView=bufferViews.push({buffer:0,byteOffset,byteLength:8*n,target:34962})-1;
    attributes["TEXCOORD_"+(i+1)]=accessors.push({type:"VEC2",bufferView,count:n,componentType:5126})-1;
  });
  Object.assign(accessors[0],{min,max});
  const materials=[],primitives=[];
  for(const s of g.sections){
    if(!s.faces)continue;
    const indices=accessors.push({bufferView:3,byteOffset:2*s.first,count:s.faces*3,componentType:5123,type:"SCALAR"})-1;
    const material=materials.push({name:s.material.path||"Slot "+s.slot,doubleSided:true,
      pbrMetallicRoughness:{baseColorFactor:[0.56,0.58,0.6,1],metallicFactor:0,roughnessFactor:0.8}})-1;
    primitives.push({attributes,indices,material,extras:{sourceSlot:s.slot}});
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


const json=b=>JSON.parse(b.toString("utf8",20,20+b.readUInt32LE(12)));
const packet=(b,m)=>previewPacket(Uint8Array.from(b).buffer,m,[10,20,30]);

test("GLB sections share attributes, preserve winding and convert to local metres",async()=>{
  const source={path:"Example.Panel",packageHash:"fixture",ref:3};
  const uv=Buffer.alloc(32);
  uv.writeFloatLE(0.75,4);
  const g={count:4,indexCount:6,uv,indices:Buffer.from([0,0,1,0,2,0,2,0,1,0,3,0]),
    position:i=>[100*(i%2),0,200*(i>>1)],normal:()=>[0,1,0],zeroNormals:[],
    sections:[{slot:0,faces:1,first:0,material:{path:"A"}},{slot:1,faces:0},
      {slot:2,faces:1,first:3,material:{path:"B"}}]};
  const b=glb(g,source),doc=json(b);
  assert.deepEqual(doc.meshes[0].primitives.map(p=>p.extras.sourceSlot),[0,2]);
  assert.deepEqual(doc.materials.map(m=>m.name),["A","B"]);
  assert.deepEqual(doc.accessors[0].max,[1,2,0]);
  const m={...source,bytes:b.length,vertices:4,triangles:2,digest:createHash("sha256").update(b).digest("hex")};
  const {bytes,center}=await packet(b,m);
  const multi=glb({...g,additional:[uv,Buffer.alloc(32)]},source);
  const multiModel={...m,uvSets:3,bytes:multi.length,digest:createHash("sha256").update(multi).digest("hex")};
  assert.equal(json(multi).meshes[0].primitives[1].attributes.TEXCOORD_2,4);
  assert.deepEqual((await packet(multi,multiModel)).bytes,bytes);
  await assert.rejects(packet(multi,{...multiModel,uvSets:2}));
  const billboard=await packet(b,{...m,billboard:true});
  assert.deepEqual(billboard.bytes.slice(0,-4),bytes);
  assert.equal(Buffer.from(billboard.bytes.slice(-4)).toString(),"BB01");
  assert.deepEqual(center,[10.5,21,30]);
  assert.equal(Buffer.from(bytes).readFloatLE(20+48+8),1);
  assert.deepEqual(Buffer.from(bytes.slice(20+96)),Buffer.concat([uv,g.indices]));
  for(const wrong of [{ref:5},{triangles:3},{vertices:8},{packageHash:"wrong"}])
    await assert.rejects(packet(b,{...m,...wrong}));
  b[b.length-1]^=1;
  await assert.rejects(packet(b,m));
});

const file=clientFile("StaticMeshes/GL_V_S.usx");
test("USX rejects unknown revisions, truncated streams and unsupported sections",{skip:!fs.existsSync(file)},()=>{
  let raw;
  const pkg=scanPackage(fs.readFileSync(file),"GL_V_S.usx",{textureMetadata:false,onPackage:r=>raw=r});
  const e=pkg.exports[20];
  const g=geometry(pkg,raw,e);
  assert.equal(g.indexCount,329*3);
  assert.throws(()=>geometry({...pkg,license:0},raw,e),/version/);
  assert.throws(()=>geometry(pkg,raw,{...e,size:g.renderEnd-1}));
  const {tagBytes}=readMaterialProperties(raw.data,raw.names,e);
  const data=Buffer.from(raw.data);
  data[e.offset+tagBytes+42]=1;
  assert.throws(()=>geometry(pkg,{...raw,data},e),/section mode/);
  if(fs.existsSync(".local/editor-tools/asset-index.exe")){
    const native=bytes=>[...nativeMeshes(".",pkg.file,pkg.sha256,bytes,[e])][0];
    const wrong=Buffer.from(raw.data);
    for(const ref of [129,e.ref]){
      wrong[e.offset+g.renderEnd-1]=ref;
      assert.match(native(wrong).error,/model reference/);
    }
    const failed=native(data);
    assert.match(failed.error,/section mode/);
    assert.equal(failed.excluded,false);
    assert.deepEqual(failed.warnings,[]);
    const unknown=Buffer.from(raw.data);
    unknown.writeUInt16LE(0,6);
    assert.match(native(unknown).error,/version/);
    assert.throws(()=>native(raw.data.subarray(0,40)));
  }
});

// Frozen warning policy before the migration to l2-export.
function expectedWarnings(g){
    const warnings=[];
    const corrected=g.sections.filter(s=>s.sourceBounds).length;
    if(corrected)warnings.push("границы секций по индексам: "+corrected);
    if(g.partialUV.length)warnings.push("неполные исходные UV: "+g.partialUV.map(([i,n])=>(i<g.uvSets?"восстановлен ":"пропущен ")+"UV"+i+" ("+n+"/"+g.vertices+")").join(", "));
    const generated=new Set(g.faceNormals);
    const preserved=g.shortNormals.filter(i=>!generated.has(i)).length;
    if(preserved)warnings.push("сохранено направление коротких нормалей: "+preserved);
    if(g.faceNormals.length)warnings.push("нормали по треугольникам: "+g.faceNormals.length);
    const unused=g.zeroNormals.filter(i=>!generated.has(i)).length;
    if(unused)warnings.push("нулевые нормали без треугольников ненулевой площади: "+unused);
    return warnings;
}

test("USX report keeps a rejected row between successful legacy GLBs",{
  skip:!fs.existsSync(".local/editor-tools/asset-index.exe")||!fs.existsSync(clientFile("StaticMeshes/FX_E_S.usx"))
},async t=>{
  const file="FX_E_S.usx";
  let raw;
  const pkg=scanPackage(fs.readFileSync(clientFile("StaticMeshes/"+file)),file,
    {textureMetadata:false,onPackage:r=>raw=r});
  if(pkg.sha256!=="f35de0cf513c389e9fed3ef54bb9cf1426a186d71099be49a48351cb0102076d"){
    t.skip("Different FX_E_S revision");
    return;
  }
  const bad=pkg.exports[31],good=pkg.exports.find(e=>e.classPath==="Engine.StaticMesh"&&e.ref!==bad.ref);
  const selected=[good,bad,good];
  const [first,excluded,last]=[...nativeMeshes(".",file,pkg.sha256,raw.data,selected)];
  assert.equal(excluded.excluded,true);
  assert.ok(first.bytes.equals(last.bytes));
  const {execFileSync}=await import("node:child_process");
  const head=Buffer.alloc(8),refs=Buffer.alloc(12);
  head.writeUInt32LE(raw.data.length);
  head.writeUInt32LE(3,4);
  selected.forEach((e,i)=>refs.writeInt32LE(e.ref,4*i));
  const legacy=execFileSync(".local/editor-tools/asset-index.exe",["--export-usx",file,pkg.sha256],{
    input:Buffer.concat([head,raw.data,refs]),windowsHide:true,maxBuffer:48*1024*1024
  });
  let at=0;
  for(const data of [first.bytes,Buffer.from(excluded.error),last.bytes]){
    assert.equal(legacy.readUInt32LE(at),data.length);
    at+=4;
    assert.ok(legacy.subarray(at,at+data.length).equals(data));
    at+=data.length;
  }
  assert.equal(at,legacy.length);
});

const towerFile="StaticMeshes/Steel_castle_Ctower_S.usx";
test("whole USX import preserves material slots and skips only the known UV0 failure",{
  skip:!fs.existsSync(".local/editor-tools/asset-index.exe")||!fs.existsSync(clientFile(towerFile))
},async t=>{
  const bytes=fs.readFileSync(clientFile(towerFile));
  const hash=createHash("sha256").update(bytes).digest("hex");
  if(hash!=="e9cd5ad6d2733bbf84c0ed94665a4754822da1f004e5db00be05823eadc1f720"){
    t.skip("Different Steel_castle_Ctower_S revision");
    return;
  }
  const dir=fs.mkdtempSync(path.join(os.tmpdir(),"l2-package-"));
  t.after(()=>fs.rmSync(dir,{recursive:true,force:true}));
  // Omit UTX dependencies deliberately. Signed material links must survive.
  const result=await compilePackage(".",dir,clientRoot(),[
    {file:towerFile,hash,bytes:bytes.length,mesh:50}
  ]);
  assert.deepEqual(result.errors,[]);
  assert.equal(result.models,49);
  assert.ok(!libraryCatalog(dir).models.some(m=>m.ref===4));
  assert.equal(result.warnings.filter(w=>w.startsWith("Steel_castle_Ctower_S.Iron_C_side_cap · ")).length,1);
  const catalog=libraryCatalog(dir);
  assert.equal(catalog.revision,result.revision);
  const meshes=catalog.registry.assets.filter(a=>a.kind==="mesh");
  assert.equal(meshes.length,49);
  assert.ok(meshes.some(a=>a.links.some(l=>l.ref<0&&l.path)));
});

const lindvior="Lindvior_Field_S.usx";
test("Lindvior Fence resolves duplicate triangles from surviving UV1",{
  skip:!fs.existsSync(".local/editor-tools/asset-index.exe")||!fs.existsSync(clientFile("StaticMeshes/"+lindvior))
},()=>{
  let raw;
  const pkg=scanPackage(fs.readFileSync(clientFile("StaticMeshes/"+lindvior)),lindvior,
    {textureMetadata:false,onPackage:r=>raw=r});
  const e=pkg.exports.find(x=>x.path==="Lindvior_Field_S.Lindvior_Base_Fence_S");
  const g=geometry(pkg,raw,e,true);
  assert.deepEqual(g.partialUV,[[1,11313]]);
  assert.equal(g.additional[0].length,11483*8);
  const [result]=nativeMeshes(".",lindvior,pkg.sha256,raw.data,[e]);
  assert.equal(result.uvSets,2);
  const doc=json(result.bytes);
  const view=doc.bufferViews[doc.accessors[doc.meshes[0].primitives[0].attributes.TEXCOORD_1].bufferView];
  const start=28+result.bytes.readUInt32LE(12)+view.byteOffset;
  assert.ok(result.bytes.subarray(start,start+view.byteLength).equals(g.additional[0]));
});

function checkRecovered(result,g,reference){
  const expected=json(reference);
  const extras=expected.meshes[0].extras;
  if(g.modelRef)extras.modelRef=g.modelRef;
  if(g.partialUV.length)extras.partialUV=g.partialUV;
  if(g.shortNormals.length)extras.shortNormals=g.shortNormals;
  const bin=b=>b.subarray(28+b.readUInt32LE(12));
  const actual=bin(result.bytes),original=bin(reference);
  const short=new Set(g.shortNormals);
  const directions=new Map([...g.zeroNormals,...short].sort((a,b)=>a-b)
    .map(i=>[i,{sum:[0,0,0],largest:[0,0,0],faces:[]}]));
  const length=v=>Math.hypot(...v);
  for(let j=0;directions.size&&j<g.indexCount;j+=3){
    const ids=[0,1,2].map(k=>g.indices.readUInt16LE((j+k)*2));
    if(!ids.some(i=>directions.has(i)))continue;
    const [a,b,c]=ids.map(i=>[0,2,1].map(k=>g.position(i)[k]));
    const [x,y,z]=b.map((v,k)=>v-a[k]),[u,v,w]=c.map((n,k)=>n-a[k]);
    const cross=[y*w-z*v,z*u-x*w,x*v-y*u];
    for(const id of ids){
      const d=directions.get(id);
      if(!d)continue;
      if(short.has(id)&&length(cross))d.faces.push(cross);
      d.sum=d.sum.map((n,k)=>n+cross[k]);
      if(length(cross)>length(d.largest))d.largest=cross;
    }
  }
  const generated=[];
  for(const [id,{sum,largest,faces}] of directions){
    if(!length(largest))continue;
    if(short.has(id)&&(length(sum)<=1e-10*length(largest)||
      faces.some(face=>face.reduce((dot,x,k)=>dot+x*sum[k],0)<=0)))continue;
    generated.push(id);
    const dir=length(sum)>1e-10*length(largest)?sum:largest;
    const offset=(g.count+id)*12;
    dir.forEach((v,k)=>assert.ok(Math.abs(actual.readFloatLE(offset+4*k)-v/length(dir))<1e-6));
    actual.copy(original,offset,offset,offset+12);
  }
  if(generated.length)extras.faceNormals=generated;
  assert.deepEqual(json(result.bytes),expected);
  assert.ok(actual.equals(original),"Unexpected BIN changes "+extras.source.path);
}

const packages=["GL_V_S.usx","FX_E_S.usx","gludio_tree_S.usx"];
test("native USX batches preserve GLB bytes, UV sets, normals and section references",{
  skip:!fs.existsSync(".local/editor-tools/asset-index.exe")||!packages.every(f=>fs.existsSync(clientFile("StaticMeshes/"+f)))
},async t=>{
  const selected=process.env.L2_VERIFY_ALL_USX==="1"?
    fs.readdirSync(clientFile("StaticMeshes")).filter(f=>/\.usx$/i.test(f)):packages;
  let checked=0,recovered=0,ranges=0,partial=0,restoredUV1=0,models=0,short=0,generated=0;
  let rebuiltShort=0,keptShort=0;
  const rejected=[],excluded=[];
  for(const file of selected){
    let raw;
    const pkg=scanPackage(fs.readFileSync(clientFile("StaticMeshes/"+file)),file,
      {textureMetadata:false,onPackage:r=>raw=r});
    const meshes=pkg.exports.filter(e=>e.classPath==="Engine.StaticMesh");
    let i=0;
    for(const result of nativeMeshes(".",file,pkg.sha256,raw.data,meshes)){
      const e=meshes[i++];
      let g,repaired=false;
      try{g=geometry(pkg,raw,e);}
      catch{
        try{g=geometry(pkg,raw,e,true);}
        catch(reason){
          assert.match(String(reason),/UV value/);
          assert.match(result.error,/non-finite UV/);
          if(result.excluded){
            assert.deepEqual(result.warnings,["исключено из импорта: повреждён UV0 (ADR 146)"]);
            excluded.push(e.path);
          }
          else rejected.push(e.path);
          continue;
        }
        repaired=true;
      }
      assert.ok(!result.error,e.path+" "+result.error);
      assert.deepEqual(result.warnings,expectedWarnings(result),e.path);
      const source={file,packageHash:pkg.sha256,ref:e.ref,path:e.path,classPath:e.classPath};
      if(repaired){
        checkRecovered(result,g,glb(g,source));
        await packet(result.bytes,{...source,vertices:g.count,triangles:g.indexCount/3,
          uvSets:1+g.additional.length,bytes:result.bytes.length,
          digest:createHash("sha256").update(result.bytes).digest("hex")});
        recovered++;
        if(g.sections.some(s=>s.sourceBounds))ranges++;
        if(g.partialUV.length)partial++;
        if(g.partialUV[0]?.[0]===1&&result.uvSets>=2)restoredUV1++;
        if(g.modelRef)models++;
        if(g.shortNormals.length){
          short++;
          const rebuilt=new Set(result.faceNormals);
          for(const id of g.shortNormals){
            if(rebuilt.has(id))rebuiltShort++;
            else keptShort++;
          }
        }
        if(result.faceNormals.length)generated++;
      }else assert.ok(result.bytes.equals(glb(g,source)),"GLB mismatch "+e.path);
      assert.deepEqual(result.sections,g.sections);
      assert.deepEqual(result.zeroNormals,g.zeroNormals);
      assert.equal(result.vertices,g.count);
      assert.equal(result.triangles*3,g.indexCount);
      assert.equal(result.uvSets,1+g.additional.length);
      checked++;
    }
    assert.equal(i,meshes.length);
  }
  assert.ok(checked>0);
  t.diagnostic(JSON.stringify({packages:selected.length,checked,recovered,ranges,partial,restoredUV1,models,short,rebuiltShort,keptShort,generated,excluded,rejected}));
});

const skip=![...packages.map(f=>clientFile("StaticMeshes/"+f)),clientFile("Maps/17_22.unr"),clientFile("Maps/17_23.unr")].every(f=>fs.existsSync(f));
function compareGraphBatches(queue){
  const expected=[],actual=[],seen=[];
  let retained=0,batch=[];
  for(const row of queue){
    if(retained+row.bytes>48*1024*1024&&batch.length){
      expected.push(batch);
      batch=[];
      retained=0;
    }
    if(!row.empty){
      batch.push(row);
      retained+=row.decoded;
    }
  }
  if(batch.length)expected.push(batch);
  batch=[];
  runGraphQueue(".",queue,row=>{
    seen.push(row);
    if(row.empty)return false;
    batch.push(row);
    return true;
  },()=>{
    if(batch.length)actual.push(batch);
    batch=[];
  });
  assert.deepEqual(seen,queue);
  assert.deepEqual(actual,expected);
  return actual.map(group=>group.length);
}

test("USX plan replays boundaries after empty and oversized packages",{
  skip:!fs.existsSync(".local/editor-tools/asset-index.exe")
},()=>{
  const m=1024*1024;
  const rows=[[20,19],[25,25,true],[29,29],[1,1],[50,50,true],[55,54],[1,1]];
  const queue=rows.map(([bytes,decoded,empty])=>({bytes:bytes*m,decoded:decoded*m,empty}));
  assert.deepEqual(compareGraphBatches(queue),[2,1,1,1]);
  assert.deepEqual(compareGraphBatches(queue.map(row=>({...row,empty:true}))),[]);
  assert.deepEqual(compareGraphBatches([]),[]);
});

test("USX plan matches the original regional selection order",{
  skip:skip||!fs.existsSync(".local/editor-tools/asset-index.exe")
},t=>{
  const sources=new Map();
  const sizes=new Map();
  const {regions,packages}=JSON.parse(runIndex(".",["--map-inventory"],null,"UNR",64));
  for(const {sha256,file,bytes} of packages){
    const source=clientFile("StaticMeshes/"+file);
    const fd=fs.openSync(source,"r"),header=Buffer.alloc(4);
    try{fs.readSync(fd,header);}finally{fs.closeSync(fd);}
    sources.set(sha256,source);
    sizes.set(sha256,{bytes,decoded:bytes-(header.readUInt32LE()===0x9e2a83c1?0:28)});
  }
  assert.equal(regions.length,2);
  const targets=new Map();
  for(const r of regions)for(const m of r.models){
    if(m.status!=="external")continue;
    const target=m.target;
    targets.set(target.packageHash+"-"+target.ref,target);
  }
  const expected=[];
  for(const [sha,file] of sources){
    const selected=[...targets.values()].filter(target=>target.packageHash===sha);
    if(selected.length)expected.push({sha,file,selected});
  }
  assert.ok(expected.length>0);
  assert.deepEqual(planModels(".",sources,regions),expected);
  const batches=compareGraphBatches(expected.map(({sha})=>({sha,...sizes.get(sha)})));
  t.diagnostic(JSON.stringify({packages:expected.length,models:targets.size,batches}));
});

test("USX plan preserves last metadata and skips unused packages",{
  skip:!fs.existsSync(".local/editor-tools/asset-index.exe")
},()=>{
  const sources=new Map([["a","a.usx"],["b","b.usx"]]);
  const row=ref=>({status:"external",target:{ref,packageHash:"b"}});
  const last=row(2);
  last.target.label="last";
  assert.deepEqual(planModels(".",sources,[{models:[row(2),{status:"local"},row(1)]},{models:[last]}]),
    [{sha:"b",file:"b.usx",selected:[last.target,row(1).target]}]);
  assert.deepEqual(planModels(".",sources,[]),[]);
  assert.throws(()=>planModels(".",sources,[{models:[row(-1)]}]),/reference/);
});

test("offline catalog reuses files and all shipped render streams round-trip",{skip},async t=>{
  const dir=fs.mkdtempSync(path.join(os.tmpdir(),"l2-glb-"));
  t.after(()=>fs.rmSync(dir,{recursive:true,force:true}));
  const catalog=compileModels(".",dir);
  fenceContacts(dir,catalog);
  checkPlacements(dir,catalog);
  assert.deepEqual(compileModels(".",dir),catalog);
  assert.deepEqual(libraryCatalog(dir),catalog);
  assert.deepEqual(catalog.versions,[catalog.revision]);
  const working=path.join(dir,"content/.registry/meshes");
  const runtime=path.join(dir,"assets/meshes");
  const {assets}=catalog.registry;
  const byId=new Map(assets.map(a=>[a.id,a]));
  assert.equal(byId.size,assets.length);
  for(const a of assets){
    assert.match(a.id,/^[a-f0-9]{16}$/);
    if(a.kind!=="mesh"){
      assert.equal(a.ir.schema,1);
      if(a.ir.status==="linked"){
        assert.equal(a.ir.order.at(-1),a.id);
        assert.equal(a.ir.order.length,new Set(a.ir.order).size);
        for(const [index,key] of a.ir.order.entries()){
          for(const dep of byId.get(key).dependencies)assert(a.ir.order.slice(0,index).includes(dep));
        }
      }else assert.deepEqual(a.ir.order,[]);
    }
    assert.deepEqual(a.dependencies,[...new Set(a.links.map(l=>l.targetId).filter(Boolean))].sort());
    for(const l of a.links)if(l.targetId)assert.equal(byId.get(l.targetId).path.toLowerCase(),l.path.toLowerCase());
  }
  const tree=catalog.models.find(m=>m.path==="gludio_tree_S.General.Gludio_ge_tree05");
  assert(!tree.game.billboard);
  const flame=catalog.models.find(m=>m.path==="FX_E_S.Flameset.Default_Flame01");
  if(fs.existsSync(clientFile("StaticMeshes/FX_E_S.usx"))){
    assert.equal(flame.game.billboard,true);
    const data=fs.readFileSync(path.join(runtime,flame.game.digest+".l2m"));
    const p=await preparedPacket(Uint8Array.from(data).buffer,flame,[0,0,0]);
    assert.equal(Buffer.from(p.bytes.slice(-4)).toString(),"BB01");
  }
  const plan={groups:[{model:tree,instances:[
    {actor:{rotation:[0,16384,0]},point:[1,2,3]},
    {actor:{drawScale3D:[-1,1,1]},point:[4,5,6]}]}]};
  let reads=0;
  const grouped=await groupPreview(plan,async url=>{
    reads++;
    return new Response(fs.readFileSync(path.join(dir,url)));
  });
  assert.equal(reads,1);
  assert.equal(grouped.command,"static-preview:group\n"+grouped.bytes.length+
    ":1,2,3:show|0,16384,0|||\n0:4,5,6:show|||-1,1,1|");
  await assert.rejects(groupPreview(plan,async()=>new Response(new Uint8Array(tree.game.bytes))),/SHA-256/);
  const mesh=byId.get(tree.assetId);
  assert.equal(mesh.path,tree.path);
  assert.deepEqual(mesh.links.map(l=>l.slot),[0,1,2]);
  if(fs.existsSync(clientFile("Textures/Gludio_Tree_T.utx"))){
    const shader=byId.get(mesh.links[2].targetId);
    assert.equal(shader.classPath,"Engine.Shader");
    assert.deepEqual(shader.links.map(l=>l.property),["Diffuse","Opacity"]);
    assert.equal(shader.links[0].targetId,shader.links[1].targetId);
    assert.equal(shader.dependencies.length,1);
    assert.equal(byId.get(shader.dependencies[0]).path,"Gludio_Tree_T.General.gludio_ge_tree05D");
  }else assert.equal(mesh.links[2].status,"missing-package");
  const known=catalog.models.filter(m=>packages.includes(m.file));
  assert.equal(known.length,62);
  assert.equal(known.reduce((n,m)=>n+m.vertices,0),38315);
  assert.equal(known.reduce((n,m)=>n+m.triangles,0),22674);
  let zeros=0;
  for(const model of known){
    const b=fs.readFileSync(path.join(working,model.digest+".glb"));
    zeros+=json(b).meshes[0].extras.zeroNormals.length;
    assert((await packet(b,model)).radius>0);
  }
  assert.equal(zeros,6);
  for(const m of catalog.models){
    const glb=fs.readFileSync(path.join(working,m.digest+".glb"));
    const mesh=fs.readFileSync(path.join(runtime,m.game.digest+".l2m"));
    const data=Uint8Array.from(mesh).buffer;
    assert.deepEqual(await preparedPacket(data,m,[10,20,30]),await packet(glb,m));
    const links=byId.get(m.assetId).links;
    assert.equal(mesh.readUInt32LE(20),links.length);
    for(const l of links){
      const at=48+24*l.slot;
      assert.equal(mesh.readUInt32LE(at+12),Number(!!l.targetId));
      if(l.targetId)assert.equal(mesh.readBigUInt64LE(at+16),BigInt("0x"+l.targetId));
    }
  }
  const treeFile=path.join(runtime,tree.game.digest+".l2m");
  const bytes=Uint8Array.from(fs.readFileSync(treeFile));
  bytes[4]^=1;
  await assert.rejects(preparedPacket(bytes.buffer,tree,[0,0,0]));
  fs.writeFileSync(treeFile,bytes);
  fs.renameSync(path.join(dir,"assets/registry"),path.join(dir,"backup-index"));
  assert.equal(libraryCatalog(dir).models.length,catalog.models.length);
  assert.ok(!libraryCatalog(dir).models[0].game);
  assert.equal(rebuildLibrary(".",dir),catalog.revision);
  assert.deepEqual(libraryCatalog(dir),catalog);
  assert.equal(createHash("sha256").update(fs.readFileSync(treeFile)).digest("hex"),tree.game.digest);
  const {revision,versions,current,models,...rest}=catalog;
  const prior={...rest,models:models.map(({game,...m})=>m)};
  const legacy=path.join(dir,"old-project/data/static-mesh");
  fs.cpSync(working,legacy,{recursive:true});
  fs.writeFileSync(path.join(legacy,"catalog.json"),JSON.stringify(prior));
  assert.equal(migrateLibrary(".",path.join(dir,"old-project")),revision);
  assert.equal(migrateLibrary(".",path.join(dir,"old-project")),false);
  const bad=structuredClone(prior);
  bad.registry.assets.push(bad.registry.assets[0]);
  assert.throws(()=>publishMeshes(".",dir,bad),/AssetId/);
  assert.deepEqual(libraryCatalog(dir),catalog);
  const next=publishMeshes(".",dir,{...prior,models:prior.models.filter(m=>m.assetId!==tree.assetId),
    registry:{...prior.registry,assets:prior.registry.assets.filter(a=>a.id!==tree.assetId)}});
  assert.notEqual(next,current);
  assert.deepEqual(libraryCatalog(dir).versions,[next,current]);
  assert.deepEqual(libraryCatalog(dir,current).models,catalog.models);
  assert.deepEqual(libraryCatalog(dir,current).registry,catalog.registry);
  assert.throws(()=>libraryCatalog(dir,"../catalog"));
  assert.equal(publishMeshes(".",dir,prior),current);
  assert.deepEqual(libraryCatalog(dir).versions,[current,next]);
  if(fs.existsSync(clientFile("Textures/Gludio_Tree_T.utx")))await compareTree(dir,prior,tree);
});

test("collection replacement preserves foreign files, numeric spelling and history",t=>{
  const root=fs.mkdtempSync(path.join(os.tmpdir(),"l2-owners-"));
  t.after(()=>fs.rmSync(root,{recursive:true,force:true}));
  const asset=id=>({id,path:"Test."+id,kind:"sound",links:[],dependencies:[],gain:0.000001});
  const x=asset("0000000000000002"),y=asset("0000000000000001");
  const sha256="a".repeat(64),output={file:"sounds/"+sha256+".ogg",sha256,bytes:42};
  const outputs=new Map([[x.id,output]]);
  publishCollection(root,"sounds",[x],{scale:0.000001},outputs);
  const revision=publishCollection(root,"other",[y],{});
  const read=(dir,id)=>JSON.parse(fs.readFileSync(path.join(root,dir,id+".json")));
  const snapshot=read("content/.registry/versions",revision);
  assert.deepEqual(snapshot.imports,{sounds:{scale:0.000001,ids:[x.id]},other:{ids:[y.id]}});
  assert.deepEqual(snapshot.assets,[y,x]);
  assert.deepEqual(read("assets/registry",snapshot.build).assets[1],{id:x.id,kind:x.kind,dependencies:[],...output});
  assert.throws(()=>publishCollection(root,"other",[y],{ids:[]}),/ID/);
  assert.throws(()=>publishCollection(root,"other",[y],{},outputs),/AssetId/);
  assert.throws(()=>publishCollection(root,"other",[y,y],{}),/AssetId/);
  assert.equal(libraryCatalog(root).current,revision);
  assert.equal(publishCollection(root,"sounds",[x],{scale:0.000001},outputs),revision);
});

test("independent collections share IDs and broken updates keep the last snapshot",t=>{
  const root=fs.mkdtempSync(path.join(os.tmpdir(),"l2-collections-"));
  t.after(()=>fs.rmSync(root,{recursive:true,force:true}));
  const sound={id:"000000000000000a",path:"Test.Sound",kind:"sound",links:[],dependencies:[]};
  const effect={id:"000000000000000b",path:"Test.Effect",kind:"effect",
    links:[{path:sound.path,targetId:sound.id}],dependencies:[sound.id]};
  const first=publishCollection(root,"sounds",[sound],{});
  const second=publishCollection(root,"effects",[effect],{});
  assert.deepEqual(libraryCatalog(root).registry.assets,[sound,effect]);
  assert.deepEqual(libraryCatalog(root,first).registry.assets,[sound]);
  assert.throws(()=>publishCollection(root,"sounds",[],{}),/Нет связи/);
  assert.throws(()=>publishCollection(root,"other",[sound],{}),/AssetId/);
  assert.equal(libraryCatalog(root).current,second);
  assert.equal(publishCollection(root,"effects",[effect],{}),second);
  assert.deepEqual(libraryCatalog(root).versions,[second,first]);
});

async function compareTree(dir,prior,tree){
  const file="Textures/Gludio_Tree_T.utx";
  const client=clientRoot();
  const oldRevision=libraryCatalog(dir).current;
  const current=importSurfaces(".",dir,client,oldRevision,tree.assetId);
  const built=libraryCatalog(dir);
  const model=built.models.find(m=>m.assetId===tree.assetId);
  assert.equal(model.game.digest,tree.game.digest);
  assert.equal(model.game.surfaces.length,3);
  assert.notEqual(current,oldRevision);
  assert.throws(()=>importSurfaces(".",dir,client,oldRevision,tree.assetId),/Версия/);
  assert.throws(()=>importSurfaces(".",dir,dir,current,tree.assetId),/пакет/);
  assert.equal(libraryCatalog(dir).current,current);
  const source=clientFile(file,client);
  const original=openPackage(source);
  let raw;
  const table=scanPackage(fs.readFileSync(source),file,{onPackage:p=>raw=p});
  const assets=new Map(built.registry.assets.map(a=>[a.id,a]));
  const load=relative=>fs.readFileSync(path.join(dir,relative));
  let levels=0;
  for(const s of model.game.surfaces){
    const a=assets.get(s.texture);
    assert.equal(a.packageHash,table.sha256);
    const source=readTexture(original,original.exports[a.ref-1]);
    const ktx=textureReader(dir,syncTree(dir))(s.digest);
    assert.equal(createHash("sha256").update(ktx).digest("hex"),s.digest);
    assert.equal(ktx.readUInt32LE(12),43);
    assert.equal(ktx.readUInt32LE(40),Math.log2(Math.max(source.mips[0].w,source.mips[0].h))+1);
    for(const [i,mip] of source.mips.entries()){
      const at=80+i*24;
      const start=Number(ktx.readBigUInt64LE(at)),size=Number(ktx.readBigUInt64LE(at+8));
      const actual=zstdDecompressSync(ktx.subarray(start,start+size));
      assert.ok(actual.equals(rgba(mip,source.f,source.palette)),a.path+" mip "+i);
      levels++;
    }
    if(s.slot===2){
      const material=assets.get(s.id);
      const {tags}=readMaterialProperties(raw.data,raw.names,table.exports[material.ref-1]);
      const values=Object.fromEntries(tags.map(t=>[t.name,t.decoded.value??t.decoded.ref]));
      assert.deepEqual(values,{Diffuse:a.ref,Opacity:a.ref,TreatAsTwoSided:true,AlphaTest:true,AlphaRef:10});
      assert.deepEqual(JSON.parse(load("assets/materials/"+s.material+".json")),
        {schema:1,type:"mask",texture:a.id,alphaRef:values.AlphaRef,doubleSided:values.TreatAsTwoSided});
    }else assert.equal(s.texture,s.id);
  }
  assert.equal(levels,27);
  const input=Uint8Array.from(load("assets/meshes/"+model.game.digest+".l2m")).buffer;
  const ready=await preparedPacket(input,model,[10,20,30],async url=>new Response(load(url)));
  const gray=await preparedPacket(input,tree,[10,20,30]);
  assert.deepEqual(ready.bytes.slice(0,gray.bytes.length),gray.bytes);
  const tail=Buffer.from(ready.bytes.slice(gray.bytes.length));
  assert.equal(tail.subarray(0,4).toString(),"SUR1");
  assert.deepEqual([0,1,2].map(i=>tail.readUInt32LE(12+44*i)),[0,0,11]);
  await assert.rejects(preparedPacket(input,model,[0,0,0],async()=>new Response("{}")),/SHA-256/);
  assert(!fs.existsSync(path.join(dir,"assets/textures")));
  fs.renameSync(path.join(dir,"assets/materials"),path.join(dir,"previous-materials"));
  assert.equal(rebuildLibrary(".",dir),current);
  assert.equal(importSurfaces(".",dir,client,current,tree.assetId),current);
  assert.equal(publishMeshes(".",dir,prior),current);
  assert.deepEqual(libraryCatalog(dir),built);
  assert.equal(libraryCatalog(dir,oldRevision).models.find(m=>m.assetId===tree.assetId).game.surfaces,undefined);
  const packages=built.registry.assets.filter(a=>a.file?.toLowerCase().endsWith(".utx"));
  if(packages.every(a=>fs.existsSync(clientFile(a.file,client))))await compareBatch(dir,client,current,prior,built);
}

test("FinalBlend preserves the framebuffer operation and rejects mismatched modes",()=>{
  const asset={classPath:"Engine.FinalBlend",links:[{property:"Material",ref:8,targetId:"a"}],dependencies:["a"]};
  const record={type:"finalBlend",textureRef:8,frame:2,mode:"alpha",twoSided:true};
  assert.equal(shaderSurface(asset,record).mode,"alpha");
  assert.throws(()=>shaderSurface(asset,{...record,mode:"add"}));
  assert.throws(()=>shaderSurface(asset,{...record,frame:1}));
});

test("shared shader slots preserve authoring flags and reject divergent links",()=>{
  const link=property=>({property,targetId:"tex",ref:5});
  const asset={kind:"material",classPath:"Engine.Shader",dependencies:["tex"],links:[link("Diffuse")]};
  const r={type:"diffusePreview",textureRef:5,outputBlending:1,twoSided:true};
  assert.deepEqual(shaderSurface(asset,r),{type:r.type,texture:"tex",outputBlending:1,twoSided:true});
  assert.throws(()=>shaderSurface(asset,{...r,outputBlending:3}));
  asset.links.push(link("Opacity"));
  assert.throws(()=>shaderSurface(asset,r));
  assert.equal(shaderSurface(asset,{...r,type:"opacityPreview"}).texture,"tex");
  asset.links[1].ref=6;
  assert.throws(()=>shaderSurface(asset,{...r,type:"opacityPreview"}));
});

async function compareBatch(dir,client,current,prior,built){
  const progress=[];
  const first=await importBatch(".",dir,client,current,line=>progress.push(line));
  assert.equal(first.ready,1);
  assert.ok(first.added>0);
  // For the checked two-region snapshot all referenced sections have a profile.
  if(first.total===335)assert.deepEqual(first.rejected,[]);
  assert.equal(first.total,first.ready+first.added+first.rejected.length);
  const requests=progress.filter(l=>l.startsWith("Пакет ")).map(l=>l.split(" · ")[1]);
  assert.equal(new Set(requests).size,first.packages);
  assert.equal(requests.length,first.packages);
  assert.notEqual(first.revision,current);
  const after=libraryCatalog(dir);
  const load=url=>fs.readFileSync(path.join(dir,url));
  const prepared=after.models.filter(m=>m.game.surfaces);
  assert.equal(prepared.length,first.ready+first.added);
  assert(prepared.some(m=>m.game.surfaces.some(s=>s.preview==="diffusePreview")));
  const big=prepared.find(m=>m.path==="gludio_tree_S.General.GeneralBigtreeLC");
  if(big){
    const leaf=big.game.surfaces.find(s=>s.slot===2);
    assert.equal(leaf.mode,"cutout");
    const data=Uint8Array.from(load("assets/meshes/"+big.game.digest+".l2m")).buffer;
    const packet=await preparedPacket(data,big,[0,0,0],async url=>new Response(load(url)));
    const tail=Buffer.from(packet.bytes).subarray(-4-44*3);
    assert.equal(tail.subarray(0,4).toString(),"SUR1");
    assert.equal(tail.readUInt32LE(4+2*44+8),129);
    const fake=structuredClone(big);
    fake.game.surfaces[2]={slot:2,empty:true,preview:"unassigned"};
    await assert.rejects(preparedPacket(data,fake,[0,0,0],async url=>new Response(load(url))));
  }
  for(const m of prepared){
    assert.equal(m.game.digest,built.models.find(a=>a.assetId===m.assetId).game.digest);
    const input=Uint8Array.from(load("assets/meshes/"+m.game.digest+".l2m")).buffer;
    await preparedPacket(input,m,[0,0,0],async url=>new Response(load(url)));
  }
  assert.equal(libraryCatalog(dir,current).models.filter(m=>m.game.surfaces).length,1);
  await assert.rejects(importBatch(".",dir,client,current),/Версия/);
  await assert.rejects(importBatch(".",dir,dir,first.revision),/пакет/);
  const again=await importBatch(".",dir,client,first.revision);
  assert.equal(again.revision,first.revision);
  assert.deepEqual(again.rejected,first.rejected);
  assert.equal(again.added,0);
  assert.equal(again.built,0);
  assert.deepEqual(libraryCatalog(dir),after);
  const digest=prepared.flatMap(m=>m.game.surfaces).find(s=>s.digest).digest;
  const readTexture=textureReader(dir,syncTree(dir));
  const expected=readTexture(digest);
  assert.equal(createHash("sha256").update(expected).digest("hex"),digest);
  assert(!fs.existsSync(path.join(dir,"assets/textures")));
  const output=prepared.flatMap(m=>m.game.surfaces).find(s=>s.material);
  const file="assets/materials/"+output.material+".json",before=load(file);
  fs.unlinkSync(path.join(dir,file));
  const repair=await importBatch(".",dir,client,again.revision);
  assert.deepEqual([repair.revision,repair.built],[again.revision,1]);
  assert.ok(before.equals(load(file)));
  fs.writeFileSync(path.join(dir,file),"bad");
  assert.equal((await importBatch(".",dir,client,again.revision)).built,1);
  assert.ok(before.equals(load(file)));
  assert.ok(readTexture(digest).equals(expected));
  assert(!fs.existsSync(path.join(dir,"target/editor-cache")));
  const retry=await importBatch(".",dir,client,again.revision);
  assert.equal(retry.added,0);
  assert.equal(retry.revision,again.revision);
  assert.deepEqual(retry.rejected,again.rejected);
  assert.equal(rebuildLibrary(".",dir),again.revision);
  assert.equal(publishMeshes(".",dir,prior),again.revision);
  syncTree(dir);
  const attrs=nativeMaterials(".",dir,client,["--attributes",again.revision]);
  const folder=path.join(dir,"content/.registry/attributes");
  const saved=JSON.parse(fs.readFileSync(path.join(folder,again.revision+".json")));
  assert.equal(saved.revision,again.revision);
  assert.equal(Object.keys(saved.meshes).length,attrs.meshes);
  assert.equal(Object.keys(saved.cubes).length,attrs.cubes);
  assert.deepEqual(saved.missing,attrs.missing);
  assert.throws(()=>nativeMaterials(".",dir,client,["--attributes","0".repeat(64)]),/Версия/);
  const scan=nativeMaterials(".",dir,client,["--animations",again.revision]);
  assert.equal(scan.revision,again.revision);
  assert.ok(Array.isArray(scan.issues));
  const native=nativeMaterials(".",dir,client,["--material-file","editor-catalog","-"]);
  assert.equal(native.revision,again.revision);
  assert.equal(native.models.length,again.total);
  assert.ok(native.autoMaterials.slots>0);
  assert.deepEqual(nativeMaterials(".",dir,client,["--material-file","editor-catalog","-"]).models,native.models);
}

test("batch frames preserve split UTF-8, binary data and boundaries, reject oversized or truncated data",async()=>{
  const collect=async chunks=>{
    const results=[];
    for await(const frame of batchFrames(chunks))results.push(frame);
    return results;
  };
  const meta={asset:"тест",record:{bytes:4}};
  const pixels=Buffer.from([0,10,255,13]);
  const head=Buffer.from(JSON.stringify(meta)+"\n");
  const data=Buffer.concat([head,pixels,Buffer.from('{"model":"a"}\n')]);
  const frames=[{meta,pixels},{meta:{model:"a"},pixels:Buffer.alloc(0)}];
  assert.deepEqual(await collect([data]),frames);
  assert.deepEqual(await collect(Array.from(data,b=>Buffer.from([b]))),frames);
  await assert.rejects(collect([head,pixels.subarray(1)]),/Неполный/);
  await assert.rejects(collect([Buffer.from('{"record":{"bytes":25165825}}\n')]),/Неверный/);
  await assert.rejects(collect([Buffer.alloc(65537)]),/Неверный/);
});

// Independent source check for the three signed yaw/scale cases in Rust.
// Compare horizontal extremities against separately placed post origins.
function fenceContacts(dir,catalog){
  const {actors,p}=scanMap(fs.readFileSync(clientFile("Maps/17_22.unr")),"17_22.unr");
  const actor=ref=>actors.find(a=>a.ref===ref);
  const fence=catalog.models.find(m=>m.path==="GL_V_S.GL_Fence04");
  const {min,max}=json(fs.readFileSync(path.join(dir,"content/.registry/meshes",fence.digest+".glb"))).accessors[0];
  for(const [id,left,right] of [[5747,5418,7048],[2746,4041,6794],[1485,821,5479]]){
    const a=actor(id);
    assert.equal(p.imports[-a.meshRef-1].path,fence.path);
    const yaw=a.rotation[1]*Math.PI/32768;
    for(const [x,post] of [[min[0],actor(left)],[max[0],actor(right)]]){
      assert.equal(p.imports[-post.meshRef-1].path,"GL_V_S.GL_Fence_pir");
      const length=x*(a.drawScale3D?.[0]??1)*(a.drawScale??1);
      const dx=(post.location[0]-a.location[0])/100;
      const dy=(post.location[1]-a.location[1])/100;
      assert.ok(Math.hypot(dx-length*Math.cos(yaw),dy-length*Math.sin(yaw))<0.1);
    }
  }
}

function placementErrors(report){
  const ids=new Set();
  let position=0,basis=0,checked=0;
  for(const region of report.regions){
    const {assigned,total,review}=region.counts;
    const flat=region.chunks.flatMap(g=>g.instances);
    assert.equal(assigned,flat.length);
    assert.equal(assigned+region.rejected.length,total);
    assert.equal(review,flat.filter(r=>r.review.length).length);
    for(const row of [...flat,...region.rejected]){
      assert.match(row.instanceId,/^[0-9a-f]{16}$/);
      assert(!ids.has(row.instanceId));
      ids.add(row.instanceId);
    }
    for(const chunk of region.chunks){
      for(const row of chunk.instances){
        const {source,scale}=row;
        const [u,v,w]=source.location;
        const world=[(u+81920)/100,w/100,(v-147456)/100];
        position=Math.max(position,Math.hypot(...world.map((n,i)=>n-(chunk.origin[i]+row.position[i]))));
        const uniform=source.drawScale??1;
        assert.deepEqual(scale.map(Math.fround),[0,2,1].map(j=>Math.fround((source.drawScale3D?.[j]??1)*uniform)));
        // Source-space axes, independently of quaternion composition, after Y/Z exchange.
        const [p,t,r]=(source.rotation??[0,0,0]).map(n=>n*Math.PI/32768);
        const {cos:C,sin:S}=Math;
        const forward=[C(p)*C(t),S(p),C(p)*S(t)];
        const up=[-C(r)*S(p)*C(t)-S(r)*S(t),C(r)*C(p),-C(r)*S(p)*S(t)+S(r)*C(t)];
        const right=[S(r)*S(p)*C(t)-C(r)*S(t),-S(r)*C(p),S(r)*S(p)*S(t)+C(r)*C(t)];
        const [x,y,z,q]=row.rotation;
        const axes=[[1-2*(y*y+z*z),2*(x*y+q*z),2*(x*z-q*y)],
          [2*(x*y-q*z),1-2*(x*x+z*z),2*(y*z+q*x)],
          [2*(x*z+q*y),2*(y*z-q*x),1-2*(x*x+y*y)]];
        basis=Math.max(basis,...[forward,up,right].map((col,i)=>Math.hypot(...col.map((v,j)=>v-axes[i][j]))));
        checked++;
      }
    }
  }
  assert.equal(ids.size,2406);
  assert(position<0.00002,"chunk position drift "+position);
  assert(basis<0.000001,"rotated axis drift "+basis);
  return {position,basis,checked};
}

function checkPlacements(dir,catalog){
  for(const region of ["17_22","17_23"]){
    const name="content/Maps/"+region+"/Terrain/height.bin";
    fs.mkdirSync(path.dirname(path.join(dir,name)),{recursive:true});
    fs.copyFileSync(name,path.join(dir,name));
  }
  const output=path.join(dir,"content/Maps/placements.json");
  const build=(revision=catalog.current,source=clientRoot())=>{
    const settings=path.join(dir,".local/editor-settings.ini");
    fs.mkdirSync(path.dirname(settings),{recursive:true});
    fs.writeFileSync(settings,"[sources]\nroot="+clientRoot()+"\n",{flag:"wx"});
    try{
      const result=spawnSync(indexPath("."),["--placements",revision],{
        cwd:dir,windowsHide:true,env:{SystemRoot:process.env.SystemRoot,PATH:dir,L2_EDITOR_IMPORT_ROOT:source},encoding:"utf8",timeout:180000
      });
      if(result.error)throw result.error;
      if(result.status!==0)throw Error(result.stderr);
      return {...JSON.parse(result.stdout),report:JSON.parse(fs.readFileSync(output))};
    }finally{fs.unlinkSync(settings);}
  };
  const first=build();
  assert(first.changed);
  assert.equal(first.report.transformsReviewed,false);
  assert.equal(first.report.revision,catalog.current);
  assert.equal(first.report.missingByPackage.reduce((n,p)=>n+p.count,0),
    first.report.regions.reduce((n,r)=>n+(r.counts.missingBuild??0),0));
  assert(placementErrors(first.report).checked>0);
  assert.equal(first.report.schema,2);
  assert(first.report.regions.every(r=>!r.counts.outside));
  const snapshot=placementSnapshot(dir);
  const rows=snapshot.regions.flatMap(r=>r.chunks.flatMap(c=>c.instances));
  assert.equal(rows.length,first.report.regions.reduce((n,r)=>n+r.counts.assigned,0));
  assert(!("source" in rows[0])&&!("path" in snapshot.models[0]));
  const ids=new Set(rows.map(row=>row.assetId));
  const scene=placementSnapshot(dir,true);
  assert.deepEqual(scene.models,snapshot.models.filter(m=>ids.has(m.assetId)));
  assert.deepEqual(scene.regions,snapshot.regions);
  const packet=placementPacket(7,snapshot);
  const view=new DataView(packet.buffer);
  assert.equal(packet.byteLength,8+76*rows.length);
  assert.equal(view.getUint32(0,true),7);
  assert.equal(view.getBigUint64(8,true),BigInt("0x"+rows[0].instanceId));
  assert.equal(view.getFloat32(44,true),Math.fround(rows[0].position[0]));
  assert.throws(()=>placementPacket(7,{...snapshot,models:[]}));
  for(const invalid of [{schema:1},{revision:"old"},{regions:[{id:"17_22",heightHash:"old"}]}]){
    fs.writeFileSync(output,JSON.stringify({...first.report,...invalid}));
    assert.throws(()=>placementSnapshot(dir));
  }
  fs.writeFileSync(output,JSON.stringify(first.report)+"\n");
  assert(first.report.regions[0].chunks.flatMap(g=>g.instances).some(a=>a.ref===466&&a.review.includes("mirror")));
  const bytes=fs.readFileSync(output);
  assert.equal(first.digest,createHash("sha256").update(bytes).digest("hex"));
  const next=build();
  assert(!next.changed);
  assert.equal(next.digest,first.digest);
  assert.throws(()=>build("stale"),/Версия/);
  assert.throws(()=>build(catalog.current,dir),/Источник изменился/);
  assert(fs.readFileSync(output).equals(bytes));
  const height=path.join(dir,"content/Maps/17_23/Terrain/height.bin");
  const previous=fs.readFileSync(height);
  fs.writeFileSync(height,previous.subarray(0,39));
  assert.throws(build,/расчёта размещений/);
  assert(fs.readFileSync(output).equals(bytes));
  assert.equal(libraryCatalog(dir).current,catalog.current);
}

function sourceGeometry(file,suffix){
  let raw;
  const pkg=scanPackage(fs.readFileSync(clientFile("StaticMeshes/"+file)),file,
    {textureMetadata:false,onPackage:p=>raw=p});
  const e=pkg.exports.find(row=>row.path.endsWith("."+suffix));
  return {pkg,e,g:geometry(pkg,raw,e)};
}

const hasFiles=files=>files.every(f=>fs.existsSync(clientFile(f)));
test("signed pitch agrees with the plane of two thin 25_14 pieces",{
  skip:!hasFiles(["Maps/25_14.unr","StaticMeshes/Godad_Dragoncave_S.usx"])
},()=>{
  const {pkg,g,e}=sourceGeometry("Godad_Dragoncave_S.usx","Godad_DC_Btmobj02");
  assert.equal(pkg.license,35);
  const heights=Array.from({length:g.count},(_,i)=>g.position(i)[2]);
  assert(Math.max(...heights)-Math.min(...heights)<21);
  const {p,actors}=scanMap(fs.readFileSync(clientFile("Maps/25_14.unr")),"25_14.unr");
  const [a,b]=[3905,4967].map(id=>actors.find(x=>x.ref===id));
  for(const actor of [a,b]){
    assert.equal(p.imports[-actor.meshRef-1].path,e.path);
    assert.equal(actor.drawScale,2);
    assert.equal(actor.prePivot,null);
  }
  assert.deepEqual(a.rotation,b.rotation);
  const [pitch,yaw,roll]=a.rotation.map(n=>n*Math.PI/32768);
  const [x,y,z]=b.location.map((n,i)=>n-a.location[i]);
  // Dot product with the rotated local up vector. This is a scene consistency
  // check, not a measurement of the original renderer's matrix.
  const {sin:S,cos:C}=Math;
  const residual=angle=>Math.abs(
    x*(-C(roll)*S(angle)*C(yaw)-S(roll)*S(yaw))+
    y*(-C(roll)*S(angle)*S(yaw)+S(roll)*C(yaw))+z*C(roll)*C(angle));
  assert(residual(pitch)<2);
  assert(residual(0)>30);
  assert(residual(-pitch)>60);
});

test("18_16 wagon pivot is parallel to the yaw axis, so transform order remains ambiguous",{
  skip:!hasFiles(["Maps/18_16.unr","StaticMeshes/Themepark_04_S.usx"])
},()=>{
  const {g,pkg}=sourceGeometry("Themepark_04_S.usx","Themepark_wagon");
  assert.equal(pkg.license,28);
  assert.equal(g.count,1366);
  const {actors}=scanMap(fs.readFileSync(clientFile("Maps/18_16.unr")),"18_16.unr");
  for(const ref of [752,1944]){
    const a=actors.find(row=>row.ref===ref);
    assert.deepEqual(a.prePivot,[0,0,50]);
    assert.equal(a.rotation[0],0);
    assert.equal(a.rotation[2],0);
    assert.equal(a.drawScale,null);
    assert.equal(a.drawScale3D,null);
  }
});

test("editor GLB and placement jobs publish without Node in a separate workspace",{skip:skip||!fs.existsSync(".local/editor-tools/asset-index.exe"),timeout:180000},async t=>{
  const start=(await import("../../scripts/editor-fixture.mjs")).editorFixture(t,Object.fromEntries(Object.keys(process.env).filter(k=>k.toLowerCase()==="path").map(k=>[k,""])));
  const project=fs.mkdtempSync(path.join(os.tmpdir(),"l2-native-"));
  t.after(()=>fs.rmSync(project,{recursive:true,force:true,maxRetries:3}));
  const worker=".local/editor-tools/asset-index.exe";
  fs.mkdirSync(path.dirname(path.join(project,worker)),{recursive:true});
  fs.copyFileSync(worker,path.join(project,worker));
  const source=clientRoot(".");
  fs.writeFileSync(path.join(project,".local/editor-settings.ini"),"[sources]\nroot="+source+"\n");
  const origin=await start(project);
  const headers={origin};
  async function request(method,name){
    const res=await fetch(origin+"/asset-compiler/"+name,{method,headers});
    return {code:res.status,body:await res.json()};
  }
  headers["x-l2-token"]=(await request("GET","status")).body.token;
  assert.equal((await request("POST","glb")).code,409);
  headers["x-l2-source"]=encodeURIComponent(source);
  assert.equal((await request("POST","glb")).code,202);
  let body;
  do{
    await new Promise(resolve=>setTimeout(resolve,250));
    ({body}=await request("GET","status"));
  }while(body.state==="running");
  assert.equal(body.state,"done",body.log);
  const catalog=libraryCatalog(project);
  assert.ok(catalog.models.length>0);
  for(const region of ["17_22","17_23"]){
    const name="content/Maps/"+region+"/Terrain/height.bin";
    fs.mkdirSync(path.dirname(path.join(project,name)),{recursive:true});
    fs.copyFileSync(name,path.join(project,name));
  }
  headers["x-l2-revision"]=catalog.current;
  assert.equal((await request("POST","placements")).code,202);
  do{
    await new Promise(resolve=>setTimeout(resolve,250));
    ({body}=await request("GET","status"));
  }while(body.state==="running");
  assert.equal(body.state,"done",body.log);
  const report=JSON.parse(fs.readFileSync(path.join(project,"content/Maps/placements.json")));
  assert.equal(report.revision,catalog.current);
  assert.deepEqual(report.regions.map(r=>r.counts.total),[1933,473]);
});
