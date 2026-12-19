import {bspFixture} from './bsp-research-path.mjs';
import assert from 'node:assert/strict';
import {existsSync} from 'node:fs';
import test from 'node:test';
import {compareMasks,inspectTrace,strips} from './bsp-v214.mjs';
import {projectedLayers} from './bsp-v213.mjs';

test('two-axis displacement contributes two strips with no double counting',()=>{
  const a = [0,0,4,4], b = [-1,1,3,5];
  const result = strips(a,b);
  assert.deepEqual(result.map(r=>r.bounds),[[3,0,4,4],[0,0,3,1]]);
  assert.equal(result.reduce((s,r)=>s+r.areaM2,0),7/10000);
  assert.deepEqual(strips(a,a),[]);
  assert.deepEqual(strips(a,[4,0,5,5]).map(r=>r.bounds),[a]);
  assert.equal(strips(a,[1,1,3,3]).length,4);
});

test('projected layers preserve sub-UE differences and exact scale conversion',()=>{
  const triangle = x=>[[[0,0],[x,0],[0,100]]];
  const {masks:[a,b,c],area} = projectedLayers([
    {mesh:triangle(100)},{mesh:[[[0,0],[1,0],[0,1]]],metres:true},
    {mesh:triangle(100-1/1024)},
  ]);
  assert.equal(a,b);
  assert.equal(area(a),0.5);
  assert.equal(area(b^c),0.5/102400);
});

const layer = (placed,rounded,replay=placed)=>({placed,rounded,prepared:placed,final:replay,replay});
const count = m=>m.toString(2).split('1').length-1;
test('equal missing areas in different locations fail the cutout and remainder checks',()=>{
  const r = compareMasks(count,0b1101n,layer(15n,15n),[layer(0n,1n)]);
  assert.equal(r.predicted,r.remainder);
  assert.equal(r.residualDifference,2);
  assert.equal(r.roundedCutoutExact,false);
  assert.equal(r.cutoutDifference,2);
});

test('overlapping peers contribute to the union once and the same rounded cutout',()=>{
  const r = compareMasks(count,8n,layer(15n,15n),[layer(3n,3n),layer(2n,6n)]);
  assert.equal(r.roundedCutoutExact,true);
  assert.equal(r.opposed,2);
  assert.equal(r.remainder,1);
  assert.equal(r.residualDifference,0);
});

const dir = [bspFixture('v214-trace'),bspFixture('v214-run')].find(d=>existsSync(d+'/history.jsonl') &&
  existsSync(d+'/visual-preview/diagnostic-collision.bci1'));
test('V214 trace separates vertical source gaps from projected rounded cutouts',{skip:!dir},()=>{
  const {history,model,faces,projectionM2:p} = inspectTrace(dir);
  assert.equal(history.steps,240);
  assert.deepEqual(history.faces.map(f=>f.afterCSG),[1,3,1,1,1]);
  assert.ok(history.faces.every(f=>f.method==='Strict'));
  assert.deepEqual(history.samples.map(s=>s.steps.map(e=>e.order)),[
    [1,130,290],[1,132,290],[1,170,290],[1,134,290]]);
  for (const s of history.samples) {
    assert.deepEqual(s.steps.map(e=>e.state),[[0,0,0],[1,0,0],[1,0,1]]);
    assert.ok(s.stable && !s.unresolved.length && !s.finite.length);
    assert.ok(Object.values(s.distance).every(d=>Math.abs(d.signedMM-1.240234375)<1e-9));
  }
  assert.deepEqual(model.disputed,[2151]);
  assert.deepEqual(Object.values(model.counts),[28,0,0,0,0]);
  const peers = faces.slice(1);
  assert.ok(peers.every(f=>Object.values(f.gapMM).every(g=>Math.abs(g-1.240234375)<1e-9)));
  const corners = peers.flatMap(f=>f.corners);
  assert.equal(corners.length,16);
  assert.ok(corners.every(c=>c.matches.length===1));
  assert.equal(corners.filter(c=>c.matches[0].deltaZ===0).length,7);
  assert.deepEqual(peers.map(f=>f.pieces.length),[0,0,2,2]);
  for (const f of peers.slice(2)) for (const c of f.corners)
    assert.deepEqual(c.deltaXY,[0.0029296875,-0.003173828125]);
  const analytic = peers.flatMap(f=>f.pieces).reduce((s,r)=>s+r.areaM2,0);
  assert.equal(p.predicted,analytic);
  assert.equal(p.roundedCutoutExact,true);
  assert.equal(p.roundedOverlap+p.roundedOutsideBase,0);
  assert.ok(p.placedCutoutDifference>0.00025);
  assert.ok(Math.abs(p.onlyV198-48.6608)<1e-10);
  assert.ok(Math.abs(p.remainder-0.0001093243123)<1e-12);
  assert.ok(p.residualDifference<1e-12 && p.roundedDifference<1e-12);
  assert.ok(p.owners.every(o=>o.preparedVsFinal===0 && o.finalVsReplay<1e-12));
});
