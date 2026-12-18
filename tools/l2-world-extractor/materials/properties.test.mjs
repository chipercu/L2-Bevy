import test from "node:test";
import assert from "node:assert/strict";
import { readMaterialProperties } from "./properties.mjs";
import { createResolver } from "./resolver.mjs";
const names=["None","Diffuse","TwoSided","InternalTime","Unknown","Opacity"];
const read=b=>readMaterialProperties(Buffer.from(b),names,{offset:0,size:b.length});
test("real shader tag layout, explicit null, bool and native tail",()=>{
  const r=read([1,5,2,2,0xd3,0,5,5,0,0,255]);
  assert.deepEqual(r.tags.map(x=>x.decoded),[{kind:"object",ref:2},{kind:"boolean",value:true},{kind:"object",ref:0}]);
  assert.equal(r.nativeBytes,1);assert.equal(r.defaultsStatus,"not-decoded");
});
test("signed compact refs, indexed raw tags, unsupported raw retained",()=>{
  const r=read([1,0x15,0xc1,1,3,0xa2,1,1,0,0,0,4,0x09,12,0]);
  assert.equal(r.tags[0].decoded.ref,-65);assert.equal(r.tags[1].index,1);
  assert.equal(r.tags[2].rawHex,"0c");assert.equal(r.tags[2].decoded.kind,"unsupported");
});
test("reject truncated, mismatched and extended index tags",()=>{
  for(const b of [[1,5],[1,0x15,1,2,0],[3,0xa2,128,0,0,0,0,0],[2,0xd3,1,0],[1,5,1]])assert.throws(()=>read(b));
});
const pkg=(file,pack,exports,imports=[])=>({file,package:pack,sha256:"fixture",exports,imports});
const obj=(path,classPath="Engine.Texture")=>({ref:1,path,classPath});
test("resolver distinguishes local, null, missing, external and class mismatch",()=>{
  const a=pkg("A.utx","A",[obj("A.T")],[{ref:-1,path:"B.Group.T",outer:-2,classPackage:"Engine",className:"Texture"},{ref:-2,path:"B",outer:0,classPackage:"Core",className:"Package"},{ref:-3,path:"B.Group.T",outer:-2,classPackage:"Engine",className:"Shader"},{ref:-4,path:"C.X",outer:-2,classPackage:"Engine",className:"Texture"}]);
  const b=pkg("B.utx","B",[obj("B.Group.T")]);
  const r=createResolver([a,b]);
  assert.equal(r("A.utx",0).status,"null");assert.equal(r("A.utx",1).status,"local");
  assert.equal(r("A.utx",-1).status,"external");assert.equal(r("A.utx",-2).status,"package");
  assert.equal(r("A.utx",-3).status,"class-mismatch");assert.equal(r("A.utx",-4).status,"missing-package");
  assert.equal(r("A.utx",2).status,"invalid");
  assert.equal(createResolver([a,b,pkg("b.U","b",[obj("b.Group.T")])])("A.utx",-1).status,"ambiguous-package");
});
