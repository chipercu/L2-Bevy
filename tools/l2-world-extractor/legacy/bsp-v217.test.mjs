import {clientFile} from "../../../scripts/client-sources.mjs";
import {bspFixture} from './bsp-research-path.mjs';
import assert from 'node:assert/strict';
import {existsSync} from 'node:fs';
import test from 'node:test';
import {classifyTriangle,contacts,inspectPrecision,measureMesh,originalEdges,section} from './bsp-v217.mjs';

test('integer normal signs separate aliased, collinear, orthogonal and reversed triangles',()=>{
  const a = [0,0,0], b = [1,0,0], c = [0,1,0], tri = [a,b,c];
  assert.equal(classifyTriangle(tri,[a,a,b]),'coincident');
  assert.equal(classifyTriangle(tri,[a,b,[0.5,0,0]]),'collinear');
  assert.equal(classifyTriangle(tri,[a,b,[0,0,1]]),'orthogonal');
  assert.equal(classifyTriangle(tri,[a,c,b]),'reversed');
  const tiny = [a,[2**-300,0,0],[0,2**-300,0]];
  assert.equal(classifyTriangle(tiny,tiny),'same');
  assert.throws(()=>classifyTriangle([a,b,a],tri),/Invalid reference/);
  assert.throws(()=>classifyTriangle(tri,[a,b,[NaN,0,0]]),/Nonfinite/);
});

test('one f32 coordinate erases a distinct edge without changing the index buffer',()=>{
  const ps = [[4,0,0],[4+2**-24,0,0],[4,1,0]];
  const result = measureMesh(ps,[[0,1,2]],Math.fround);
  assert.equal(result.positions,2);
  assert.equal(result.zeroEdges,1);
  assert.equal(result.sharedGroups,1);
  assert.deepEqual(result.defects,[{id:0,result:'coincident'}]);
  assert.throws(()=>contacts(ps,[[0,1,2]]),/incidence/);
});

test('two closed tetrahedra share coordinates but preserve two oppositely paired index edges',()=>{
  const points = [[0,4,4],[1,4,4],[0,5,4],[0,4,5],
    [0,4,4],[1,4,4],[0,4-2**-24,4],[0,4,3]];
  const first = [[0,1,2],[1,0,3],[2,1,3],[0,2,3]];
  const tris = [...first,...first.map(t=>t.map(i=>i+4))];
  const groups = contacts(points,tris);
  assert.equal(groups.length,1);
  assert.equal(groups[0].hits.length,4);
  const a = section(points,groups[0],Number);
  assert.equal(a.alternating,true);
  assert.equal(a.minAngle,Math.PI/2);
  const b = section(points,groups[0],Math.fround);
  assert.equal(b.alternating,false);
  assert.deepEqual(b.collapsed,[4]);
});

test('source contour comparison keeps partial spans and third-party owners and ignores point touches',()=>{
  const report = {origin:[0,0,0],positions:[[0,0,0],[50,0,0],[0,100,0],[200,0,0]],
    surfaces:[{ref:7,face:2}],nodes:[{id:1,surface:0,ids:[0,1,2]},{id:2,surface:0,ids:[1,3,2]}]};
  assert.deepEqual(originalEdges(report,{left:[0.5,0,0],right:[3,0,0]},Number),
    [{node:2,owner:'7/2',forward:true,full:false,lengthMM:1500}]);
});

const dir = [bspFixture('v217-trace'),bspFixture('v214-trace'),bspFixture('v214-run')]
  .find(d=>existsSync(d+'/visual-preview/solid-owners.csv'));
test('verified replay keeps three contact intervals in split positions and loses one side in f32',
  {skip:!dir || !existsSync(clientFile("Maps/17_22.unr"))},()=>{
    const {vertices,triangles,results,contacts:rows,direct} = inspectPrecision(dir);
    const {canonical,single,split} = results;
    assert.equal(vertices,4822);
    assert.equal(triangles,9548);
    assert.equal(canonical.positions,4816);
    assert.equal(canonical.sharedGroups,3);
    assert.equal(canonical.counts.same,9548);
    assert.deepEqual(split,canonical);
    assert.deepEqual(single.counts,{coincident:150,collinear:144,reversed:11,orthogonal:0,same:9243});
    assert.deepEqual([single.positions,single.zeroEdges,single.sharedGroups],[4721,91,199]);
    assert.deepEqual(single.defects.filter(d=>d.result==='reversed').map(d=>d.id),
      [406,507,637,667,2256,4509,7300,8296,8542,9513,9528]);
    assert.equal(direct.counts.same,7322);
    assert.equal(direct.excluded,16);
    assert.deepEqual(direct.defects,[]);
    assert.equal(rows.length,3);
    for (const {hits,sections,original,originalF32} of rows) {
      assert.equal(hits.length,4);
      assert.equal(sections.canonical.alternating,true);
      assert.deepEqual(sections.canonical.order,sections.split.order);
      assert.ok(Math.abs(sections.canonical.lengthMM-sections.split.lengthMM)<1e-9);
      const short = hits.some(h=>h.owner==='272/4');
      assert.deepEqual(sections.single.collapsed,short?[3266]:[]);
      if (!short) assert.deepEqual(sections.single.order,sections.canonical.order);
      for (const edges of [original,originalF32]) {
        assert.ok(edges.every(e=>e.full));
        assert.deepEqual(edges.map(e=>e.owner),short?['272/0','237/0']:['299/4','151/4']);
        assert.deepEqual(edges.map(e=>e.forward),[true,false]);
      }
    }
  });
