import test from "node:test";
import assert from "node:assert/strict";
import { createClassIndex,auditMaterialImports } from "./classes.mjs";
import { createResolver } from "./resolver.mjs";
import { buildDefaultEvidence } from "./defaults.mjs";
import { readObjectPropertyBinding } from "./class-evidence.mjs";
import { materialGraphs } from "./inventory.mjs";
function analyzeDependencies(nodes) {
  const {cycles,cycleDetails,...summary}=materialGraphs({nodes},"--dependencies");
  return {cycles,cycleDetails,summary,closure:(id,{limit=4096}={})=>
    materialGraphs({nodes},"--closure",id,String(limit))};
}
const cls=(ref,path,superPath)=>({ref,path,name:path.split(".").at(-1),classRef:0,classPath:"Core.Class",superPath});
const obj=(ref,path,classPath,outer=0)=>({ref,path,name:path.split(".").at(-1),classPath,outer});
const pkg=(file,packageName,exports,imports=[])=>({file,package:packageName,sha256:"fixture",exports,imports});
const engine=pkg("Engine.u","Engine",[cls(1,"Engine.Material","Core.Object"),cls(2,"Engine.Texture","Engine.Material"),cls(3,"Engine.Shader","Engine.Material"),obj(4,"Engine.Material.DefaultMaterial","Core.ObjectProperty",1),obj(5,"Engine.Texture.DetailScale","Core.FloatProperty",2),obj(6,"Engine.TextureA","Engine.Texture")]);
test("class ancestry and declarations distinguish missing, cyclic and incompatible classes",()=>{
 const c=createClassIndex([engine,pkg("A.u","A",[cls(1,"A.C","A.D"),cls(2,"A.D","A.C")])]);
 assert.equal(c.isA("Engine.Texture","Engine.Material"),"derived");
 assert.equal(c.isA("Engine.Shader","Engine.Texture"),"incompatible");
 assert.equal(c.isA("A.C","Engine.Texture"),"unknown");
 assert.equal(c.ancestry("A.C").status,"cycle");
 assert.equal(c.ancestry("Missing.C").status,"missing-package");
 assert.equal(c.property("Engine.Texture","DefaultMaterial").owner,"Engine.Material");
 assert.equal(c.property("Engine.Texture","NotDeclared").status,"undeclared");
});
test("resolver accepts a proven subclass without accepting unrelated classes",()=>{
 const p=pkg("A.utx","A",[],[
 {path:"Engine.TextureA",classPackage:"Engine",className:"Material",outer:-3},
 {path:"Engine.TextureA",classPackage:"Engine",className:"Shader",outer:-3},
 {path:"Engine",classPackage:"Core",className:"Package",outer:0}
 ]);
 const r=createResolver([p,engine]);
 assert.equal(r("A.utx",-1).compatibility,"derived");
 assert.equal(r("A.utx",-1).status,"external");
 assert.equal(r("A.utx",-2).status,"class-mismatch");
});
test("default evidence retains explicit null and zero, and resolves refs in the declaring package",()=>{
 const make=(name,type,decoded)=>({name,type,decoded,index:null,offset:0,rawHex:"00"});
 const rows=[{path:"Engine.Material",ref:1,start:20,status:"candidate",tags:[make("DefaultMaterial",5,{kind:"object",ref:6})]},
 {path:"Engine.Texture",ref:2,start:20,status:"candidate",tags:[make("DetailScale",4,{kind:"number",value:8})]}];
 const a={classPath:"Engine.Texture",properties:{tags:[make("DefaultMaterial",5,{kind:"object",ref:0}),make("DetailScale",4,{kind:"number",value:0})]}};
 const b={classPath:"Engine.Texture",properties:{tags:[]}};
 const report={packages:[{materials:[a,b]}]};
 const c=createClassIndex([engine]);
 const s=buildDefaultEvidence(report,rows,engine,c,createResolver([engine],c));
 assert.equal(a.defaultsEvidence.inherited.length,0);
 assert.equal(a.properties.tags[0].decoded.ref,0);
 assert.equal(a.properties.tags[1].decoded.value,0);
 assert.equal(b.defaultsEvidence.inherited.find(x=>x.name==="DefaultMaterial").reference.target.file,"Engine.u");
 assert.equal(b.defaultsEvidence.status,"candidate-only");
 assert.equal(s.explicitOverrides,2);assert.equal(s.inheritedCandidates,2);
});
test("object property declaration validates exact class target and signed imports",()=>{
 const b=Buffer.alloc(13);b.writeInt32LE(1,3);b[11]=0;b[12]=1;
 assert.equal(readObjectPropertyBinding(b,["None"],engine.exports,[]).classPath,"Engine.Material");
 b[12]=0x81;
 assert.equal(readObjectPropertyBinding(b,["None"],engine.exports,[{className:"Class",path:"Core.Object"}]).classPath,"Core.Object");
 assert.throws(()=>readObjectPropertyBinding(b,["None"],engine.exports,[{className:"Package",path:"Core"}]));
});
test("graph closure and cycles are bounded and distinguish shared and broken references",()=>{
 const n=(id,...targets)=>({id,edges:targets.map(targetId=>({kind:"material",targetId}))});
 const r=analyzeDependencies([n("a","b","b"),n("b","a","c"),n("c","c"),n("d","b","missing")]);
 assert.deepEqual(r.cycles,[["a","b"],["c"]]);
 assert.equal(r.summary.brokenTargets,1);
 assert.equal(r.summary.sharedTargets,2);
 assert.deepEqual(r.closure("a"),{status:"complete",ids:["a","b","c"],unresolved:0});
 assert.equal(r.closure("a",{limit:2}).status,"limit");
 assert.equal(r.closure("d").status,"incomplete");
 assert.equal(r.closure("missing").status,"unknown-root");
});

test("texture animation links are classified separately from generic cycles",()=>{
 const n=(id,target,property)=>({id,source:{classPath:"Engine.Texture"},edges:[{kind:"material",targetId:target,property}]});
 assert.equal(analyzeDependencies([n("a","b","AnimNext"),n("b","a","AnimNext")]).cycleDetails[0].classification,"texture-animation-links");
 assert.equal(analyzeDependencies([n("a","b","AnimNext"),n("b","a","FallbackMaterial")]).cycleDetails[0].classification,"unclassified-reference-cycle");
});
test("material import audit counts only proven material classes",()=>{
 const imports=[
 {ref:-1,path:"Engine.TextureA",classPackage:"Engine",className:"Material",outer:0},
 {ref:-2,path:"Missing.T",classPackage:"Engine",className:"Texture",outer:0},
 {ref:-3,path:"Missing.Other",classPackage:"Core",className:"Object",outer:0}
 ];
 const p=pkg("Maps/A.unr","A",[],imports),index=createClassIndex([p,engine]);
 const r=auditMaterialImports({packages:[p]},index,createResolver([p,engine],index));
 assert.equal(r.materialImports,2);
 assert.equal(r.status.external,1);
 assert.equal(r.status["missing-package"],1);
 assert.equal(r.bySourceKind["world-map"].unresolved,1);
 assert.equal(r.missingRoots[0].package,"Missing");
});
