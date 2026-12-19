import {bspFixture} from './bsp-research-path.mjs';
import assert from 'node:assert/strict';
import {existsSync} from 'node:fs';
import test from 'node:test';
import {compareRoles,enclosed} from './bsp-sky-role.mjs';

const a=[0,0,0], b=[1,0,0], c=[0,1,0], d=[0,0,1];
const tetrahedron = [[a,c,b],[a,b,d],[a,d,c],[b,c,d]];

test('closed volume membership is independent of global winding and translation',()=>{
  for (const offset of [0,1200]) {
    const move = p=>p.map(x=>x+offset);
    const mesh = tetrahedron.map(t=>t.map(move));
    assert.equal(enclosed(mesh,move([0.1,0.1,0.1])),true);
    assert.equal(enclosed(mesh,move([0.5,0.5,0.5])),false);
    assert.equal(enclosed(mesh.map(t=>t.toReversed()),move([0.1,0.1,0.1])),true);
  }
});

test('ambiguous winding and coincident vertices are not occupancy evidence',()=>{
  assert.throws(()=>enclosed(tetrahedron,a),/vertex/);
  assert.throws(()=>enclosed(tetrahedron.slice(1),[0.1,0.1,0.1]),/winding/);
  assert.throws(()=>enclosed(tetrahedron.concat(tetrahedron),[0.1,0.1,0.1]),/winding/);
});

const capped = [bspFixture('v203-trace/visual-preview'),bspFixture('v203-local-trace')]
  .find(p=>existsSync(p+'/solid-owners.csv'));
const open = bspFixture('v205-surface/visual-preview');
const local = capped && existsSync(open+'/solid-owners.csv') && existsSync(bspFixture('v199/neighbor/myLevel.t3d'));
test('sky-only role replay preserves source triangles and exposes artificial cap',{skip:!local},()=>{
  const r = compareRoles(capped,open);
  assert.equal(r.otherSolid,9338);
  assert.equal(r.otherSheets,266);
  assert.equal(r.sourceFaces,54);
  assert.equal(r.surface,162);
  assert.equal(r.closed,r.surface+r.cap);
  assert.ok(Math.abs(r.capArea-0.204909952)<1e-9);
  assert.deepEqual(r.reports.map(x=>x.model),['Model400','Model5']);
  for (const m of r.reports) {
    assert.equal(m.skyActorInside,true);
    assert.equal(m.bothSky,42);
    assert.equal(m.opposite,42);
    assert.deepEqual(m.capTests,{tested:48,opposite:48,bothSky:48,sameLeaf:48});
    assert.ok(m.surface.onlyModel<0.00012 && m.surface.onlyReplay<0.00013);
  }
});
