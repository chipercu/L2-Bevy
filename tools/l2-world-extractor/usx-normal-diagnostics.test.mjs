import test from 'node:test';
import assert from 'node:assert/strict';
import {normalEvidence} from './usx-normal-diagnostics.mjs';

function sample(ids){
  const indices=Buffer.alloc(ids.length*2);
  ids.forEach((v,k)=>indices.writeUInt16LE(v,k*2));
  return {indices,shortNormals:[0,1,2],zeroNormals:[],
    sections:[{first:0,faces:ids.length/3}],
    position:id=>[[0,0,0],[1,0,0],[0,1,0]][id],
    normal:id=>[[0,0,-1e-6],[0,0,1e-6],[1e-6,0,0]][id]};
}

test('compare directions after handedness change and exclude degenerate triangles',()=>{
  assert.deepEqual(normalEvidence(sample([0,1,2,1,1,2])),{
    oppositePairs:0,short:3,negative:1,nearTangent:1,noDirection:0});
});

test('count opposite winding once per pair and only inside a material section',()=>{
  const g=sample([0,1,2,1,0,2]);
  assert.deepEqual(normalEvidence(g),{
    oppositePairs:1,short:3,negative:0,nearTangent:0,noDirection:3});
  g.sections=[{first:0,faces:1},{first:3,faces:1}];
  assert.equal(normalEvidence(g).oppositePairs,0);
  assert.equal(normalEvidence(sample([0,1,2,1,2,0])).oppositePairs,0);
});
