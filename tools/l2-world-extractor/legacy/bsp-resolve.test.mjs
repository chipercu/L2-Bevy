import test from 'node:test';
import assert from 'node:assert/strict';
import {createHash} from 'node:crypto';
import {encodeGeometry} from './bsp-binary.mjs';
import {resolve} from './bsp-resolve.mjs';
test('review binds geometry and rejects unresolved transforms',()=>{
 const report={schemaVersion:1,complete:true,coordinateSystem:'UE source units',brushes:[{ref:7,orderIndex:0,csgOper:1,polygons:[{base:[0,0,0],normal:[0,0,1],textureU:[1,0,0],textureV:[0,1,0],vertices:[[0,0,0],[1,0,0],[0,1,0]],flags:0,materialRef:-1}]}]};
 const geometry=encodeGeometry(report);
 const review={geometrySha256:createHash('sha256').update(geometry).digest('hex'),origin:[0,0,0],brushes:[{ref:7,operation:'union',affine:[1,0,0,0,1,0,0,0,1,10,20,30]}]};
 const result=resolve(report,geometry,review);assert.equal(result.overlay.length,164);assert.equal(result.overlay.readDoubleLE(140),10);assert.equal(result.ops[0],0);
 assert.throws(()=>resolve(report,geometry,{...review,geometrySha256:'0'.repeat(64)}));
 assert.throws(()=>resolve(report,geometry,{...review,brushes:[{...review.brushes[0],affine:null}]}));
});
