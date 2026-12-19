import {bspFixture} from './bsp-research-path.mjs';
import assert from 'node:assert/strict';
import {existsSync} from 'node:fs';
import test from 'node:test';
import {analyze,crossing,intervals,sample,update} from './bsp-history.mjs';

const t = z=>[[0,0,z],[1,0,z],[0,1,z]];
test('opposed samples exclude original coverage and keep the distance sign',()=>{
  const s = sample([t(0)],[t(-0.0005).reverse()],[]);
  assert.equal(s.signedMM,-0.5);
  assert.equal(s.overlap,0.5);
  assert.throws(()=>sample([t(0)],[t(1)],[]),/orientation/);
  assert.throws(()=>sample([t(0)],[t(1).reverse()],[t(0)]),/unique/);
});

test('a subdivision edge has one depth, distinct layers are ambiguous',()=>{
  const p = [0.5,0.5,0], n = [0,0,1];
  assert.equal(crossing([t(1),[[1,1,1],[1,0,1],[0,1,1]]],p,n),1000);
  assert.equal(crossing([t(1)],[2,2,0],n),null);
  assert.throws(()=>crossing([t(1),t(2)],p,n),/Multiple/);
});

test('state changes respect subtraction and undecided point classifications',()=>{
  assert.equal(update(0,'subtract',-1),0);
  assert.equal(update(1,'union',-1),1);
  assert.equal(update(1,'subtract',-1),-1);
  assert.equal(update(-1,'union',0),-1);
  assert.equal(update(-1,'subtract',1),0);
  assert.equal(update(-1,'union',1),1);
  assert.throws(()=>update(0,'unknown',1));
});

test('segment traversal detects a thin intermediate leaf even if endpoints agree',()=>{
  const r = {nodes:[
    {surface:0,p:[1,0,0,-81920],links:[-1,1,2],pair:[0,0],leaves:[-1,-1]},
    {surface:0,p:[1,0,0,-81919.99],links:[-1,-1,-1],pair:[2,0],leaves:[4,-1]},
  ],surfaces:[{ref:1,face:0}]};
  for (const d of [-1,1]) {
    const a = intervals(r,[0,0,0],[d,0,0],-1,1);
    assert.deepEqual(a.map(x=>x.leaf),[-1,4,-1]);
    assert.ok(Math.abs(a[1].hi-a[1].lo-0.1)<1e-9);
  }
});

const dir = [bspFixture('v208-trace'),bspFixture('v208-run')].find(d=>existsSync(d+'/history.jsonl') &&
  existsSync(d+'/visual-preview/diagnostic-collision.bci1'));
test('pinned history separates source gaps, clipping and native tree intervals',{skip:!dir},()=>{
  const r = analyze(dir);
  assert.equal(r.steps,240);
  assert.deepEqual(r.samples.map(s=>s.state),[[1,0,1],[0,1,0],[1,0,1],[1,0,1]]);
  assert.deepEqual(r.samples.map(s=>s.segments.map(h=>h.zone)),[[0,0],[3,3],[0,2,0],[0,2,0]]);
  assert.ok(r.samples.every(s=>s.stable && !s.finite.length && !s.unresolved.length));
  assert.equal(r.samples[1].distance.roundedUE.signedMM,0);
  assert.ok(Math.abs(r.samples[0].signedMM-1.240234375)<1e-9);
  for (const [i,s] of r.samples.entries()) {
    const {prepared,afterCSG,replay,placed} = s.distance;
    assert.ok(Math.abs(prepared.signedMM-afterCSG.signedMM)<1e-8);
    assert.ok(Math.abs(prepared.signedMM-replay.signedMM)<1e-8);
    assert.ok(Math.abs(prepared.signedMM-placed.signedMM-(i===3?0.0208218573:0))<1e-8);
  }
});
