import test from "node:test";
import assert from "node:assert/strict";
import { buildMaterialCatalog } from "./inventory.mjs";
const tag=(name,ref,reference)=>({name,index:null,offset:0,rawHex:"00",decoded:{kind:"object",ref},reference});
const mat=(ref,path,tags=[])=>({ref,path,classPath:"Engine.Shader",properties:{tags,defaultsStatus:"not-decoded"}});
const pkg=(file,packageName,materials)=>({file,package:packageName,sha256:"fixture",version:123,license:37,materials});
test("catalog keeps resolved, null, missing and non-catalog edges distinct",()=>{
 const target={file:"A.utx",ref:2,path:"A.T",classPath:"Engine.Texture"};
 const m=mat(1,"A.S",[tag("Diffuse",2,{status:"local",target}),tag("Opacity",0,{status:"null"}),tag("Detail",-1,{status:"missing-package"}),tag("Palette",3,{status:"local",target:{...target,ref:3,classPath:"Engine.Palette"}})]);
 const p=pkg("A.utx","A",[m,mat(2,"A.T")]);
 const r=buildMaterialCatalog({packages:[p]});
 assert.equal(r.runtimeReady,false);
 assert.equal(r.nodes[0].id,"a/a.s");
 assert.deepEqual(r.nodes[0].edges.map(e=>e.kind),["material","null","unresolved","non-catalog-object"]);
 assert.equal(r.nodes[0].edges[0].targetId,"a/a.t");
 assert.equal(r.summary.edges,4);
 assert.equal(r.summary.materialEdges,1);
 assert.equal(r.summary.catalogSha256.length,64);
 const reordered=buildMaterialCatalog({packages:[{...p,materials:[...p.materials].reverse()}]});
 assert.deepEqual(r,reordered);
});
test("ambiguous package paths do not acquire a stable material id",()=>{
 const a=pkg("A.utx","A",[mat(1,"A.S")]),b=pkg("a.u","a",[mat(1,"a.S")]);
 const r=buildMaterialCatalog({packages:[b,a]});
 assert.equal(r.summary.identityConflicts,2);
 assert.ok(r.nodes.every(n=>n.id===null));
 assert.deepEqual(r,buildMaterialCatalog({packages:[a,b]}));
});
test("duplicate source refs fail rather than overwrite",()=>{
 const p=pkg("A.utx","A",[mat(1,"A.S"),mat(1,"A.T")]);
 assert.throws(()=>buildMaterialCatalog({packages:[p]}),/duplicate source object/);
});
