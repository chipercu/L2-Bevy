import {bspFixture} from './bsp-research-path.mjs';
import test from 'node:test';
import assert from 'node:assert/strict';
import {existsSync} from 'node:fs';
import {align} from './bsp-v222-trials.mjs';
import {compareInterval,inspect} from './bsp-v222.mjs';

function ring() {
  const [a,b,c,d] = [[0,1,0],[1,1,0],[1,0,1],[0,0,1]];
  const e = [0,2,2];
  return {ref:1,polygons:[[a,b,c,d],[a,e,b],[a,d,e],[b,e,c],[c,e,d]]
    .map(vertices=>({vertices,normal:[0,-1,1]}))};
}

test('both corners move on all three incident faces without changing the source',()=>{
  const source = ring();
  const {brush,change} = align(source,0,0);
  assert.deepEqual(source,ring());
  assert.deepEqual(change,{ref:1,face:0,axis:1,shift:-1,incident:[0,1,2,3]});
  assert.deepEqual(brush.polygons[0].normal,[0,-1,0]);
  const moved = brush.polygons.flatMap(p=>p.vertices).filter(p=>p[2]===0);
  assert.equal(moved.length,6);
  assert.ok(moved.every(p=>p[1]===0));
});

test('reject incomplete incidence and collisions with an existing vertex',()=>{
  const a = ring(), b = ring();
  a.polygons.splice(1,1);
  assert.throws(()=>align(a,0,0),/Incomplete/);
  b.polygons[1].vertices[1] = [0,0,0];
  assert.throws(()=>align(b,0,0),/Collapsed/);
  assert.throws(()=>align(ring(),0,NaN),/displaced/);
});

test('the two UE owners must span the interval with opposite transformed winding',()=>{
  const trial = new Map(), interval = {left:[1,0,0],right:[2,0,0]};
  const native = ['a','b'].map((owner,i)=>({owner,full:true,forward:i===0}));
  const hit = ()=>compareInterval(trial,interval,native).match;
  const edge = (a,b)=>[[[a,0,0],[b,0,0],[0,1,0]]];
  trial.set('a',edge(3,0)).set('b',edge(1,2));
  assert.ok(hit());
  trial.set('other',edge(1,1.1));
  assert.ok(!hit());
  trial.delete('other');
  trial.set('b',edge(1.1,2));
  assert.ok(!hit());
  trial.set('b',edge(2,1));
  assert.ok(!hit());
});

const root = bspFixture('v222-final');
test('five rejected V222 variants preserve the control and distinguish contacts from ownership',
  {skip:!existsSync(root+'/runs.json')},()=>{
    const {runs,planes} = inspect(root);
    const all = Object.values(runs);
    assert.deepEqual(all.map(v=>[v.triangles,v.contacts,v.counts.collinear+v.counts.coincident,
      v.counts.reversed,v.edges.filter(e=>e.match).length,v.differences.length]),[
      [9548,3,294,11,0,18],[9450,1,287,11,2,16],[9518,2,266,11,0,14],
      [9420,0,259,11,2,12],[9408,0,255,13,3,12],
    ]);
    assert.deepEqual(planes.filter(p=>!p.nodes.length).map(p=>p.key).sort(),
      ['237/5','272/4','299/3','309/2','309/5']);
    for (const v of all) {
      assert.equal(v.unresolved.length+v.counts.orthogonal,0);
      assert.ok(Math.abs(v.gap.allFour-33.09078476)<1e-8);
      for (const mm of [v.gap.minGapMM,v.gap.maxGapMM]) assert.ok(Math.abs(mm-3.30810546875)<1e-9);
      assert.ok(Math.abs(v.coverage['272/0'].onlyTrial-0.971873314)<1e-9);
    }
    assert.deepEqual(runs.both.edges.find(e=>!e.match).edges.map(e=>e.owner).sort(),['272/0','309/5']);
    assert.deepEqual(runs.corner.differences.filter(i=>!runs.original.differences.includes(i)),
      [24,25,26,27,34,35]);
    for (const k of ['151/3','299/3','309/2']) assert.equal(runs.corner.coverage[k].onlyTrial,0);
  });
