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
import {glb,compileModels} from "./static-glb.mjs";
import {importSurfaces,publishCollection,libraryCatalog,migrateLibrary,publishMeshes,rebuildLibrary} from "../../scripts/asset-library.mjs";
import {previewPacket,preparedPacket} from "../../web/static-glb.mjs";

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
});

const packages=["GL_V_S.usx","FX_E_S.usx","gludio_tree_S.usx"];
const skip=![...packages.map(f=>clientFile("StaticMeshes/"+f)),clientFile("Maps/17_22.unr"),clientFile("Maps/17_23.unr")].every(f=>fs.existsSync(f));
test("offline catalog reuses files and all shipped render streams round-trip",{skip},async t=>{
  const dir=fs.mkdtempSync(path.join(os.tmpdir(),"l2-glb-"));
  t.after(()=>fs.rmSync(dir,{recursive:true,force:true}));
  const catalog=compileModels(".",dir);
  assert.deepEqual(compileModels(".",dir),catalog);
  assert.deepEqual(libraryCatalog(dir),catalog);
  assert.deepEqual(catalog.versions,[catalog.revision]);
  const working=path.join(dir,"content/meshes");
  const runtime=path.join(dir,"assets/meshes");
  const {assets}=catalog.registry;
  const byId=new Map(assets.map(a=>[a.id,a]));
  assert.equal(byId.size,assets.length);
  for(const a of assets){
    assert.match(a.id,/^[a-f0-9]{16}$/);
    assert.deepEqual(a.dependencies,[...new Set(a.links.map(l=>l.targetId).filter(Boolean))].sort());
    for(const l of a.links)if(l.targetId)assert.equal(byId.get(l.targetId).path.toLowerCase(),l.path.toLowerCase());
  }
  const tree=catalog.models.find(m=>m.path==="gludio_tree_S.General.Gludio_ge_tree05");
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
    const ktx=load("assets/textures/"+s.digest+".ktx2");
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
  fs.renameSync(path.join(dir,"assets/textures"),path.join(dir,"previous-textures"));
  fs.renameSync(path.join(dir,"assets/materials"),path.join(dir,"previous-materials"));
  assert.equal(rebuildLibrary(".",dir),current);
  assert.equal(importSurfaces(".",dir,client,current,tree.assetId),current);
  assert.equal(publishMeshes(".",dir,prior),current);
  assert.deepEqual(libraryCatalog(dir),built);
  assert.equal(libraryCatalog(dir,oldRevision).models.find(m=>m.assetId===tree.assetId).game.surfaces,undefined);
}
