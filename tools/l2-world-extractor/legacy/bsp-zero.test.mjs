import test from "node:test";
import assert from "node:assert/strict";
import {encodeGeometry,geometryMatches} from "./bsp-binary.mjs";
import {candidateReview} from "./bsp-candidate.mjs";
import {createHash} from "node:crypto";
test("JSON roundtrip loses negative zero only",()=>{
 const report={schemaVersion:1,complete:true,coordinateSystem:"UE source units",brushes:[{ref:1,orderIndex:0,csgOper:1,polygons:[{materialRef:0,flags:0,base:[-0,0,0],normal:[0,0,1],textureU:[1,0,0],textureV:[0,1,0],vertices:[[0,0,0],[1,0,0],[0,1,0]]}]}]};
 const bytes=encodeGeometry(report),round=JSON.parse(JSON.stringify(report));
 assert(!encodeGeometry(round).equals(bytes));
 assert(geometryMatches(round,bytes));
 const changed=Buffer.from(bytes);changed.writeDoubleLE(1,40);
 assert(!geometryMatches(round,changed));
 const scale={scale:[1,1,1],shearRate:0};
 const transform={location:[0,0,0],prePivot:[0,0,0],mainScale:scale,postScale:scale,
   rotation:null,rawCsg:{type:1,rawHex:"01"}};
 round.sourceSha256="a".repeat(64);
 const audit={complete:true,sourceSha256:round.sourceSha256,version:123,license:37,
   brushes:[{ref:1,orderIndex:0,transform}]};
 const policy={rotation:"assume-zero",pivot:"location-minus-prepivot",order:"level-array",operations:{1:"union"}};
 const review=candidateReview(round,bytes,audit,policy);
 assert.equal(review.geometrySha256,createHash("sha256").update(bytes).digest("hex"));
 assert.throws(()=>candidateReview(round,changed,audit,policy),/geometry mismatch/);
});
