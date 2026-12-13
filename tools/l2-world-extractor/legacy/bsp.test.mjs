import test from "node:test";
import assert from "node:assert/strict";
import { decodePolys } from "./bsp-polys.mjs";
import { resolveShortModel } from "./bsp-links.mjs";
import { readLevelOrder } from "./bsp-level.mjs";
const i32=n=>{const b=Buffer.alloc(4);b.writeInt32LE(n);return b;};
const f32=n=>{const b=Buffer.alloc(4);b.writeFloatLE(n);return b;};
const poly=()=>Buffer.concat([Buffer.of(0),i32(1),i32(1),Buffer.of(3),...Array(21).fill(0).map(f32),i32(0),Buffer.of(0,129,0,0,129),f32(0),i32(0)]);
const pkg=data=>({version:123,license:37,names:["None"],data,exports:[],objectName:r=>({10:"Engine.Model",11:"Engine.Polys",12:"Engine.Level",13:"Engine.Brush"})[r]??""});
test("polygon geometry and signed material reference",()=>{
 const data=poly();const p=decodePolys(pkg(data),{dataOffset:0,size:data.length});
 assert.equal(p.length,1);assert.equal(p[0].vertices.length,3);assert.equal(p[0].materialRef,-1);
});
test("reject truncated and trailing data and unsupported version",()=>{
 const data=poly();for(const size of [data.length-1,data.length+1])assert.throws(()=>decodePolys(pkg(Buffer.concat([data,Buffer.of(0)])),{dataOffset:0,size}));
 assert.throws(()=>decodePolys({...pkg(data),license:23},{dataOffset:0,size:data.length}),/Unsupported/);
});
test("short model resolves exact positive export",()=>{
 const model=Buffer.alloc(72);model[55]=2;const data=Buffer.concat([model,poly()]);const p=pkg(data);
 p.exports=[{classRef:10,size:72,dataOffset:0},{classRef:11,size:data.length-72,dataOffset:72}];
 assert.equal(resolveShortModel(p,1).polysRef,2);data[55]=1;assert.throws(()=>resolveShortModel(p,1),/Polys/);
});
test("Level preserves order and rejects duplicate brushes",()=>{
 const data=Buffer.concat([Buffer.of(0),i32(0),i32(0),i32(2),i32(2),Buffer.of(3,2)]);
 const p=pkg(data);p.exports=[{classRef:12,dataOffset:0,size:data.length},{classRef:13},{classRef:13}];
 assert.deepEqual(readLevelOrder(p,1).brushRefs,[3,2]);data[data.length-1]=3;assert.throws(()=>readLevelOrder(p,1),/Duplicate/);
});
