import {clientFile} from "../../../scripts/client-sources.mjs";
import {bspFixture} from './bsp-research-path.mjs';
import test from 'node:test';
import assert from 'node:assert/strict';
import {existsSync} from 'node:fs';
import {box,classify,inspect} from './bsp-space-audit.mjs';
import {readModelTables} from './bsp-model400.mjs';

function cube(ref,offset) {
  const fields = {CsgOper:'CSG_Subtract',Location:'(X='+offset+',Y=0,Z=0)',
    PrePivot:'(X=0,Y=0,Z=0)',MainScale:'(SheerAxis=SHEER_ZX)',PostScale:'(SheerAxis=SHEER_ZX)'};
  const corners = [];
  for (const z of [0,8]) for (const x of [0,8]) for (const y of [0,8]) corners.push([x,y,z]);
  const polygons = [[0,1,3,2],[4,6,7,5],[0,4,5,1],[2,3,7,6],[0,2,6,4],[1,5,7,3]]
    .map(loop=>({vertices:loop.map(id=>corners[id])}));
  return {ref,fields,polygons};
}

test('reject rotated or repeated faces and unknown table layouts',()=>{
  const a = cube(1,0);
  a.fields.Rotation='(Yaw=1)';
  assert.throws(()=>box(a,1),/subtractive/);
  delete a.fields.Rotation;
  a.polygons[1]=a.polygons[0];
  assert.throws(()=>box(a,1),/Repeated/);
  assert.throws(()=>readModelTables(Buffer.alloc(0),[],'other'),/Unknown/);
  assert.throws(()=>readModelTables(Buffer.alloc(1894),[],'Model5'),/Unexpected array/);
});

test('adjacent boxes share one cap while disjoint coplanar sides stay separate',()=>{
  const boxes = [0,8,32].map((x,i)=>box(cube(i,x),i));
  const nodes = [{p:[1,0,0,8],links:[-1,-1],pair:[1,2],leaves:[0,1]}];
  const r = classify(nodes,boxes);
  assert.equal(r.points,34);
  assert.deepEqual(r.errors,{empty:0,filled:16,mainOnly:28});
  const caps = r.walls.filter(w=>w.shared);
  assert.equal(caps.length,1);
  assert.deepEqual(caps[0].pair.map(h=>h.zone),[2,1]);
  nodes[0].leaves[0]=-1;
  assert.throws(()=>classify(nodes,boxes),/Ambiguous/);
});

const local = [bspFixture('v199/neighbor/myLevel.t3d'),bspFixture('v199/out/myLevel.t3d'),
  'bsp-v188-test2.bundle/manifest.json',clientFile("Maps/17_22.unr"),clientFile("Maps/17_23.unr")].every(existsSync);
test('two saved models agree on shell occupancy with different sky zone indices',{skip:!local},()=>{
  const reports = [inspect(false),inspect(true)];
  assert.deepEqual(reports.map(r=>r.sky),[{zone:1,leaf:1},{zone:2,leaf:4}]);
  assert.deepEqual(reports.map(r=>r.nodes),[2666,61]);
  for (const {probes,detail,sky} of reports) {
    assert.deepEqual(probes.errors,{empty:16,filled:0,mainOnly:12});
    const caps = probes.walls.filter(w=>w.shared);
    assert.equal(caps.length,1);
    assert.ok(caps[0].pair.every(hit=>hit.zone===sky.zone));
    assert.equal(detail.tested,42);
    assert.equal(detail.skyOnBothSides,42);
  }
});
