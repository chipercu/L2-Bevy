import test from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import {clientRoot} from "../../../scripts/client-sources.mjs";
import { scanPackage } from "./package-tables.mjs";
import { readMaterialProperties } from "./properties.mjs";
import { createResolver } from "./resolver.mjs";
import { inventory } from "./inventory.mjs";

const root=clientRoot();
const rel="Textures/GL_CV_LOD_T.utx";
const read=rel=>fs.readFileSync(path.join(root,rel));

test("original Salvation LOD shader links diffuse and opacity to the same texture", {skip:!root||!fs.existsSync(path.join(root,rel))},()=>{
  const results=[];
  const p=scanPackage(read(rel),rel,{onPackage({data,names,exports}){
    for(const e of exports.filter(x=>x.classPath==="Engine.Shader")){
      results.push({e,props:readMaterialProperties(data,names,e)});
    }
  }});
  assert.equal(p.version,123);assert.equal(p.license,37);
  assert.equal(results.length,2);
  const resolve=createResolver([p]);
  for(const {e,props} of results){
    const tag=name=>props.tags.find(x=>x.name===name);
    assert.ok(e.name.endsWith("_m"));
    assert.equal(tag("Diffuse").decoded.kind,"object");
    assert.equal(tag("Diffuse").decoded.ref,tag("Opacity").decoded.ref);
    const target=resolve(rel,tag("Diffuse").decoded.ref);
    assert.equal(target.status,"local");
    assert.equal(target.target.classPath,"Engine.Texture");
    assert.equal(tag("TwoSided").decoded.value,true);
    assert.ok(props.nativeBytes>0);
  }
});
const mesh="StaticMeshes/GL_sl_st.usx",texture="Textures/GL_sl_tx.utx";
test("original USX imports resolve to actual UTX texture exports",{skip:!root||![mesh,texture].every(x=>fs.existsSync(path.join(root,x)))},()=>{
  const a=scanPackage(read(mesh),mesh),b=scanPackage(read(texture),texture);
  const resolve=createResolver([a,b]);
  for(const name of ["GL_sl_tx.Stone004","GL_sl_tx.Stone004_1"]){
    const imp=a.imports.find(i=>i.path.toLowerCase()===name.toLowerCase());
    assert.ok(imp,name);
    const r=resolve(mesh,imp.ref);
    assert.equal(r.status,"external",name);
    assert.equal(r.target.path.toLowerCase(),name.toLowerCase());
    assert.equal(r.target.classPath,"Engine.Texture");
  }
});

const roots=["System-ru","Textures","StaticMeshes","Animations","Maps"];
test("original audit catalog exports provenance and real shader dependency edges",{skip:!root||!roots.every(x=>fs.existsSync(path.join(root,x)))||!fs.existsSync(path.join(root,rel))},()=>{
  const report=inventory(root,{includeCatalog:true,only:new Set([rel.toLowerCase(),"system-ru/engine.u","system-ru/core.u"])}),catalog=report.materialCatalog;
  assert.equal(report.summary.failures,0);
  assert.equal(catalog.runtimeReady,false);
  assert.equal(catalog.summary.identityConflicts,0);
  assert.equal(catalog.summary.propertyErrors,0);
  const source=catalog.nodes.find(n=>n.source.path?.toLowerCase().endsWith(".gl_cv_chimney_lod_m"));
  assert.ok(source);
  assert.match(source.source.objectSha256,/^[a-f0-9]{64}$/);
  assert.match(source.source.packageSha256,/^[a-f0-9]{64}$/);
  const diffuse=source.edges.find(e=>e.property==="Diffuse"),opacity=source.edges.find(e=>e.property==="Opacity");
  assert.equal(diffuse.kind,"material");
  assert.equal(diffuse.targetId,opacity.targetId);
  assert.ok(catalog.nodes.some(n=>n.id===diffuse.targetId&&n.source.classPath==="Engine.Texture"));
  assert.equal(catalog.summary.catalogSha256,report.summary.materialCatalog.catalogSha256);
});
