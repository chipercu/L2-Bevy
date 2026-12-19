import {bspFixture} from './bsp-research-path.mjs';
import assert from 'node:assert/strict';
import {existsSync} from 'node:fs';
import test from 'node:test';
import {audit,strip} from './bsp-v223.mjs';

test('272 strip requires a crossing at the same X on both horizontal edges',()=>{
  const quad = (l,r)=>[[0,0,l],[2,0,r],[2,3,r],[0,3,l]];
  const base = quad(0,0), cutter = quad(1,-3);
  assert.equal(strip(base,cutter).area,4.5);
  assert.throws(()=>strip(base,quad(1,0)),/crossing/);
  cutter[2][2] = -2;
  assert.throws(()=>strip(base,cutter),/geometry/);
});

const root = bspFixture('v222-final');
test('V198 strip, Model400 depth and V222 probe regressions',
  {skip:!existsSync(root+'/runs.json')},()=>{
    const {box,stages,oppositeArea,bounds,sections,regressions} = audit(root);
    assert.ok(Math.abs(box.area-0.9718733139)<1e-9);
    assert.deepEqual(stages.map(s=>[s.ref,s.boundary===0]),[[272,false],[375,true],[338,true]]);
    for (const a of [oppositeArea,...stages.map(s=>s.area),...bounds.map(b=>b.area)])
      assert.ok(Math.abs(a-box.area)<1e-9);
    assert.deepEqual(bounds.map(b=>b.key),['375/0','272/2']);
    assert.ok(bounds[0].max < -2.109 && bounds[1].min > 3.689);
    let last = 0;
    for (const {hitsMM:[a,b],path} of sections) {
      assert.ok(a===0); // Either sign of zero is on the plane.
      assert.ok(b<last && b>-0.001221);
      last = b;
      assert.deepEqual(path.filter(r=>r.lo===0 || r.hi===0).map(r=>[r.zone,r.leaf]),
        [[3,45],[3,47]]);
    }
    assert.deepEqual(regressions.map(r=>r.i),[24,25,26,27,34,35]);
    for (const {i,trace} of regressions) for (const {name,hits,state,differs} of trace) {
      const changed = i<28 ? name==='corner' : ['wall','both','corner'].includes(name);
      assert.equal(differs,changed);
      assert.equal(state,Number(changed));
      const refs = i<28 ? (changed?[125,202]:[125,202,309]) : (changed?[125,299]:[125]);
      assert.deepEqual(hits.map(h=>h[0]),refs);
    }
  });
