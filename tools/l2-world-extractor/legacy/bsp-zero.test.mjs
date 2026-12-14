import test from "node:test";
import assert from "node:assert/strict";
import {encodeGeometry,geometryMatches} from "./bsp-binary.mjs";
test("JSON roundtrip loses negative zero only",()=>{
 const report={schemaVersion:1,complete:true,coordinateSystem:"UE source units",brushes:[{ref:1,orderIndex:0,csgOper:1,polygons:[{materialRef:0,flags:0,base:[-0,0,0],normal:[0,0,1],textureU:[1,0,0],textureV:[0,1,0],vertices:[[0,0,0],[1,0,0],[0,1,0]]}]}]};
 const bytes=encodeGeometry(report),round=JSON.parse(JSON.stringify(report));
 assert(!encodeGeometry(round).equals(bytes));
 assert(geometryMatches(round,bytes));
 const changed=Buffer.from(bytes);changed.writeDoubleLE(1,40);
 assert(!geometryMatches(round,changed));
});
