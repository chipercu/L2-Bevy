import {bspFixture} from './bsp-research-path.mjs';
import assert from 'node:assert/strict';
import {existsSync} from 'node:fs';
import test from 'node:test';
import {constants,inspect,sourceCut,stations,trial} from './bsp-v221.mjs';

test('compare the stored plane constant with the rounded dot, including a translation by one ULP',()=>{
  const ps = [[-79659,1,2],[-79659,2,2],[-79659,2,3],[-79659,1,3]];
  assert.equal(constants(ps,[-1,0,0,79659]).matches,true);
  assert.equal(constants(ps,[-1,0,0,79658.9921875]).matches,false);
  assert.equal(constants(ps,[1,0.00001,0,-79659]).matches,true);
  assert.throws(()=>constants(ps.slice(1),[1,0,0,-79659]),/four finite/);
});

test('horizontal edge intersection excludes extrapolation, ties and wrong height',()=>{
  const ps = [[0,0,1],[4,2,1],[4,2,0],[0,0,0]];
  assert.equal(sourceCut(ps,[8,0.5,1]),1);
  assert.equal(sourceCut(ps.toReversed(),[8,0,1]),0);
  assert.throws(()=>sourceCut(ps,[0,3,1]),/unique/);
  assert.throws(()=>sourceCut(ps,[0,0,2]),/horizontal/);
  assert.throws(()=>sourceCut([[1,0,1],[2,0,1]],[0,0,1]),/unique/);
});

test('shared cuts give a single station per interval, empty spans are rejected',()=>{
  const left = [-90,0,0], right = [-80,0,0];
  const sectors = [{direction:[1,0],owners:['a','b'],paired:true}];
  const section = {rows:Array(2).fill({changes:[{xUE:-90},{xUE:-82}]})};
  const probes = stations({left,right,sectors,section});
  assert.deepEqual(probes.map(p=>p.axis[0]),[-86,-86,-81,-81]);
  assert.throws(()=>stations({left,right:[-82,0,0],sectors,section}),/interior/);
});

test('changing an offset in a query copy reports both improvements and regressions',()=>{
  const nodes = [{p:[1,0,0,-81919],links:[-1,-1],leaves:[-1,2],pair:[0,1]}];
  const rows = [0,1].map(state=>({point:[0.02,0,0],state,model:{leaf:2}}));
  const {variants} = trial(nodes,0,[-81917,-81917],rows);
  assert.equal(variants.length,1);
  assert.deepEqual(variants[0].flips.map(f=>f.agrees),[false,true]);
  assert.equal(nodes[0].p[3],-81919);
  assert.throws(()=>trial(nodes,0,[-81918],rows),/Ambiguous/);
});

const dir = [bspFixture('v221b-trace'),bspFixture('v221-final-trace')].find(d=>existsSync(d+'/history.jsonl'));
test('verified history localizes both plane offsets and the crossing of face 237/0',
  {skip:!dir || !existsSync(bspFixture('v199/out/myLevel.t3d'))},()=>{
    const r = inspect(dir);
    assert.deepEqual([r.steps,r.rows.length,r.modelDifferences,r.pairDifferences],[240,56,18,4]);
    assert.equal(r.rows.filter(p=>p.model.backOnZeroLeaf!==p.model.leaf).length,6);
    assert.ok(r.rows.every(p=>p.steps.every(s=>s.hit===1)));
    const [wall,cut] = r.faces;
    assert.deepEqual(wall.nodes.map(n=>n.points.filter(p=>p.onPlane).map(p=>p.index)),
      [[1143],[1147],[1149,1150,1148,1144]]);
    for (const corner of r.corners.slice(0,2))
      assert.deepEqual([...new Set(corner.exact.map(p=>p.ref))],[281]);
    assert.deepEqual(wall.changes.map(c=>[c.ref,c.pieces]),[[299,1],[281,5]]);
    for (const stage of [wall.prepared,...wall.changes,wall.mesh])
      assert.deepEqual([stage.min,stage.max],[79659,79659]);
    assert.equal(wall.matches,false);
    assert.equal(cut.matches,true);
    assert.equal(cut.nodes[0].id,2537);
    assert.ok(cut.ds.every(d=>d!==cut.nodes[0].p[3]));
    assert.ok(Math.abs(r.shortCut.sourceToEndMM)<1e-9);
    assert.ok(Math.abs(r.shortCut.nativeToEndMM-0.02131764035)<1e-9);
    for (const [i,t] of r.trials.entries()) for (const v of t.variants) {
      assert.equal(v.flips.length,i===0?4:8);
      assert.equal(v.flips.filter(f=>f.agrees).length,v.flips.length/2);
    }
    assert.equal(r.wedge.length,6);
    for (const p of r.wedge) {
      assert.ok(Math.abs(p.mesh.widthMM-p.radius*0.00173611111)<1e-10);
      assert.ok(Math.abs(p.mesh.widthMM-p.prepared.widthMM)<1e-10);
    }
    assert.equal(r.transverse.length,2);
    for (const p of r.transverse) {
      assert.deepEqual(p.states,[1,1,0,0]);
      assert.equal(p.hits.length,1);
      const [{key,d}] = p.hits;
      assert.equal(key,'237/0');
      assert.ok(d>p.mm[1] && d<p.mm[2]);
      assert.ok(Math.abs(p.prepared-d)<1e-9 && Math.abs(p.final-d)<1e-9);
    }
    const far = r.rows.filter(p=>Boolean(p.state)!==p.paired);
    assert.ok(far.every(p=>p.owners.join()==='272/4,309/2' && p.steps.at(-1).ref===237));
  });
