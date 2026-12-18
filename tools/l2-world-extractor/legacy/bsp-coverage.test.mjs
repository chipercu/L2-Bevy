import test from 'node:test';
import assert from 'node:assert/strict';
import {coverage,compareFace} from './bsp-coverage.mjs';
import {contactEdges} from './bsp-sections.mjs';

test('contact spans preserve direction, gaps and multiple owners',()=>{
  const p=[0,1,2], q=[1,1,2], r=[2,1,2], s=[0,0,0];
  assert.deepEqual(contactEdges([[p,r,s],[q,p,s],[q,r,s]],[0,3,1,2]),[
    {lo:0,hi:1,forward:1,count:2},
    {lo:1,hi:2,forward:2,count:2},
    {lo:2,hi:3,forward:0,count:0},
  ]);
});

const a = [0,0], b = [1,0], c = [1,1], d = [0,1];
test('union ignores duplicate triangles and alternate diagonals',()=>{
  assert.deepEqual(coverage([[a,b,c],[a,c,d],[a,b,c]],[[a,b,d],[d,b,c]]),
    {onlyZ:0,onlyV198:0,common:1});
});
test('edge crossing inside a slab and equal total areas',()=>{
  assert.deepEqual(coverage([[a,b,c]],[[a,b,d]]),{onlyZ:.25,onlyV198:.25,common:.25});
});
test('missing thin face and offset perpendicular to the projection',()=>{
  const tri = [[0,0,0],[0,1,0],[0,0,1e-8]];
  assert.equal(compareFace([], [tri]).onlyV198,5e-9);
  const f = compareFace([tri],[tri.map(([,y,z])=>[2,y,z])]);
  assert.equal(f.common,5e-9);
  assert.equal(f.depth,2);
});
test('a shared projection frame isolates changes in the input triangulation',()=>{
  const flat = [[0,0,0],[1,0,0],[0,1,0]];
  const tilted = [[0,0,0],[1,0,0],[0,1,1]];
  assert.equal(compareFace([tilted],[],[flat]).onlyZ,0.5);
  assert.ok(compareFace([tilted],[]).onlyZ>0.7);
});
