import test from "node:test";
import assert from "node:assert/strict";
import { scanPackage } from "./package-tables.mjs";
import { buildInventory } from "./inventory.mjs";

function fixture() {
  const names = ["Core","Class","Material","Texture","Sample"];
  const u32 = n => {const b=Buffer.alloc(4);b.writeUInt32LE(n>>>0);return b;};
  const nameTable=Buffer.concat(names.map(n=>Buffer.concat([Buffer.from([n.length+1]),Buffer.from(n+"\0"),u32(0)])));
  const importTable=Buffer.concat([Buffer.from([0,1]),u32(0),Buffer.from([0])]);
  const entry=(cls,sup,name)=>Buffer.concat([Buffer.from([cls,sup]),u32(0),Buffer.from([name]),u32(0),Buffer.from([0])]);
  const exports=Buffer.concat([entry(0,0,2),entry(0,1,3),entry(2,0,4)]);
  const header=Buffer.concat([0x9e2a83c1,(37<<16)|123,0,names.length,36,3,36+nameTable.length+importTable.length,1,36+nameTable.length].map(u32));
  return Buffer.concat([header,nameTable,importTable,exports]);
}
test("zero-sized export entries and local class inheritance",()=>{
  const p=scanPackage(fixture(),"original_system/Engine.u");
  assert.equal(p.version,123);
  assert.equal(p.exports[2].classPath,"Engine.Texture");
  assert.equal(p.exports[1].superPath,"Engine.Material");
  assert.equal(p.exports[2].offset,0);
  assert.equal(p.issues.length,0);
  const report=buildInventory([p]);
  assert.equal(report.summary.materialObjects,1);
  assert.equal(report.summary.materialCounts["Engine.Texture"],1);
  assert.equal(report.summary.importStatus.missing,1);
  assert.deepEqual(report,buildInventory([p]));
});
test("111 and 121 wrappers",()=>{
  const raw=fixture();
  for(const version of [111,121]){
    const file="Engine.u", k=version===111?0xac:[...file.toLowerCase()].reduce((s,c)=>s+c.charCodeAt(0),0)&255;
    const encrypted=Buffer.from(raw.map(x=>x^k));
    const p=scanPackage(Buffer.concat([Buffer.from("Lineage2Ver"+version,"utf16le"),encrypted]),file);
    assert.equal(p.exports[2].classPath,"Engine.Texture");
  }
});
test("malformed tables and unsupported wrapper fail closed",()=>{
  assert.throws(()=>scanPackage(fixture().subarray(0,35),"Engine.u"));
  const broken=fixture();broken.writeUInt32LE(0xffffffff,12);
  assert.throws(()=>scanPackage(broken,"Engine.u"),/invalid names table/);
  assert.throws(()=>scanPackage(Buffer.alloc(40),"bad.utx"),/unsupported package wrapper/);
});
test("case-insensitive package collision does not resolve silently",()=>{
  const p=scanPackage(fixture(),"Engine.u");
  const q=scanPackage(fixture(),"engine.U");
  const report=buildInventory([p,q]);
  assert.equal(report.summary.packageCollisions[0].id,"engine");
  assert.equal(report.summary.materialObjects,0);
});
