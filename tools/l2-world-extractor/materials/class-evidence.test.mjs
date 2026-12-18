import test from "node:test";
import assert from "node:assert/strict";
import { readMaterialProperties } from "./properties.mjs";
import { mipFormatCandidates, readEnumEvidence, readByteEnumBinding, readPaletteEvidence } from "./class-evidence.mjs";
const names=["None","M","Matrix","XPlane","YPlane","ZPlane","WPlane","Plane","W","X","Y","Z"];
function matrix(mutate=false){
 const plane=axis=>Buffer.concat([8,9,10,11].map((n,i)=>{
   const b=Buffer.alloc(6);b[0]=mutate&&axis===0&&i===0?9:n;b[1]=0x24;
   b.writeFloatLE([3,0,1,2][i]===axis?1:0,2);return b;
 }).concat(Buffer.from([0])));
 const payload=Buffer.concat([3,4,5,6].map((n,i)=>Buffer.concat([Buffer.from([n,0x5a,7,25]),plane(i)])).concat(Buffer.from([0])));
 return Buffer.concat([Buffer.from([1,0x5a,2,payload.length]),payload,Buffer.from([0])]);
}
test("nested tagged Matrix preserves named planes and components",()=>{
 const b=matrix(),r=readMaterialProperties(b,names,{offset:0,size:b.length});
 assert.equal(r.tags[0].decoded.kind,"matrix");
 assert.deepEqual(r.tags[0].decoded.planes,{XPlane:{X:1,Y:0,Z:0,W:0},YPlane:{X:0,Y:1,Z:0,W:0},ZPlane:{X:0,Y:0,Z:1,W:0},WPlane:{X:0,Y:0,Z:0,W:1}});
 assert.equal(r.tags[0].rawHex.length,234);
});
test("duplicate Matrix components remain unsupported with raw evidence",()=>{
 const b=matrix(true),r=readMaterialProperties(b,names,{offset:0,size:b.length});
 assert.equal(r.tags[0].decoded.kind,"unsupported");
 assert.equal(r.tags[0].rawHex.length,234);
});
test("mip length candidates never choose ambiguous formats",()=>{
 assert.deepEqual(mipFormatCandidates([{width:4,height:4,bytes:16}]),[0,7,8]);
 assert.deepEqual(mipFormatCandidates([{width:8,height:8,bytes:64},{width:4,height:4,bytes:16},{width:2,height:2,bytes:4}]),[0]);
 assert.deepEqual(mipFormatCandidates([]),[]);
});

test("enum evidence requires known prefix and complete name list",()=>{
 const names=["None","E_First","E_Second"];
 assert.deepEqual(readEnumEvidence(Buffer.from([0,0,0,2,1,2]),names,[]).values,["E_First","E_Second"]);
 assert.throws(()=>readEnumEvidence(Buffer.from([0,0,0,2,1,2,0]),names,[]));
 assert.throws(()=>readEnumEvidence(Buffer.from([0,0,1,2,1,2]),names,[]));
});
test("byte property enum reference uses exact declared export",()=>{
 const b=Buffer.alloc(13);b.writeInt32LE(1,3);b[11]=0;b[12]=1;
 const r=readByteEnumBinding(b,["None"],[{classPath:"Core.Enum",path:"Engine.E"}]);
 assert.equal(r.enumPath,"Engine.E");
 assert.throws(()=>readByteEnumBinding(b,["None"],[{classPath:"Core.Class"}]));
});
test("palette evidence requires 256 complete entries",()=>{
 const b=Buffer.concat([Buffer.from([0,0x40,4]),Buffer.alloc(1024)]);
 const r=readPaletteEvidence(b,["None"],{offset:0,size:b.length,classPath:"Engine.Palette"});
 assert.equal(r.entries,256);assert.equal(r.bytes,1024);assert.equal(r.sha256.length,64);
 assert.throws(()=>readPaletteEvidence(b,["None"],{offset:0,size:b.length-1,classPath:"Engine.Palette"}));
});
