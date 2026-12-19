import {clientFile} from "../../scripts/client-sources.mjs";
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
import {previewPacket} from "../../web/static-glb.mjs";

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
  assert.deepEqual(JSON.parse(fs.readFileSync(path.join(dir,"catalog.json"))),catalog);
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
    const b=fs.readFileSync(path.join(dir,model.digest+".glb"));
    zeros+=json(b).meshes[0].extras.zeroNormals.length;
    assert((await packet(b,model)).radius>0);
  }
  assert.equal(zeros,6);
});
