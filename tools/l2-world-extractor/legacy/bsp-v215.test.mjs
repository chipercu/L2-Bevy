import {clientFile} from "../../../scripts/client-sources.mjs";
import {bspFixture} from './bsp-research-path.mjs';
import assert from 'node:assert/strict';
import test from 'node:test';
import {existsSync} from 'node:fs';
import {extract} from './bsp-direct.mjs';
import {classify,indexEdges,sameBoundary,tagEvidence} from './bsp-v215-contours.mjs';
import {checkSides,inspectGeometry,interpolate,outline,wallKeys} from './bsp-v215.mjs';

test('require an entire reversed edge in exactly one brush wall',()=>{
  const a=[0,0,0], b=[1,0,0], c=[0,1,0], d=[0,0,1];
  const brush = {ref:5,polygons:[[a,b,c],[b,a,d],[a,c,d],[c,b,d]].map(vertices=>({vertices}))};
  assert.deepEqual(wallKeys(brush,0),['5/1','5/3','5/2']);
  brush.polygons.push(brush.polygons[1]);
  assert.throws(()=>wallKeys(brush,0),/unique/);
  brush.polygons.pop();
  brush.polygons[1].vertices.reverse();
  assert.throws(()=>wallKeys(brush,0),/unique/);
});

test('projected outline splits longer sides, cancels common subsegments and checks the owner',()=>{
  const p = [[0,0],[0,2],[2,2],[2,0],[2,1],[3,2],[3,1]].map(q=>[...q,0]);
  const rectangles = [[0,1,2,3],[4,2,5,6]].map((ids,i)=>({
    ids,owner:i+'/5',walls:ids.map((_,j)=>i+'/'+j),
  }));
  const {visible,hidden} = outline(rectangles,p,p.keys());
  assert.equal(hidden.length,1);
  assert.equal(visible.length,7);
  const segment = visible.filter(e=>e.a===4 && e.b===3);
  const side = {a:3,b:4,owner:'0/2'}, base = {a:4,b:3,owner:'9/4'};
  const check = ()=>checkSides(segment,new Map([['3/4',[side,base]]]),'9/4')[0].paired;
  assert.equal(check(),true);
  side.owner='0/3';
  assert.equal(check(),false);
  side.owner='0/2';
  side.a=4;
  side.b=3;
  assert.equal(check(),false);
  assert.throws(()=>outline(rectangles,[...p,[2,1,1]],new Set([0,1,2,3,4,5,6,7])),/Ambiguous/);
});

test('a projected reversal can have a nonzero 3D triangle and a different spatial boundary',()=>{
  const points = [[0,0,0],[2,0,0],[1,0,1],[3,0,0],[3,1,0],[0,1,0]];
  const old = [[0,1,2,3,4,5]], sorted = [[0,2,1,3,4,5]];
  assert.ok(sameBoundary(points.map(([x,y])=>[x,y]),old,sorted));
  assert.equal(sameBoundary(points,old,sorted),false);
  assert.equal(classify(points,[0,1,2],[0,0,1]),'edgeOn');
  points[2][2]=0;
  assert.equal(classify(points,[0,1,2],[0,0,1]),'zero');
  assert.ok(sameBoundary(points,old,sorted));
  assert.equal(sameBoundary(points,old,[[5,4,3,2,1,0]]),false);
});

test('interpolation retains strict crossings and distinguishes unrounded heights',()=>{
  const a=[1,0,0], b=[1,3,1], p=[1,1,Math.fround(1/3)];
  const r = interpolate(a,b,p,[0,-1,0,-1]);
  assert.ok(r.exact && r.unroundedMM!==0);
  assert.throws(()=>interpolate(a,b,p,[0,1,0,0]),/strict/);
});

test('tags follow incoming edges, with no inherited tag on hypothetical new arcs',()=>{
  const tree = {nodes:[{first:0},{first:3}],polygons:[{ids:[0,1,2]},{ids:[1,0,3]}],
    second:[-1,10,-1,-1,10,-1]};
  assert.deepEqual(tagEvidence(indexEdges(tree)),{untagged:4,groups:1,pairs:1});
  const changed = indexEdges(tree,new Map([[0,[0,2,1]]]));
  assert.equal(changed.get('0/1')[0].tag,null);
  assert.deepEqual(tree.polygons[0].ids,[0,1,2]);
  tree.second[4]=11;
  assert.throws(()=>tagEvidence(indexEdges(tree)),/Inconsistent/);
});

test('Model5 independently checks the incoming tag interpretation',
  {skip:!existsSync(clientFile("Maps/17_23.unr"))},()=>{
    let result;
    extract('17_23',undefined,(_,tree)=>{result=tagEvidence(indexEdges(tree));});
    assert.deepEqual(result,{untagged:30,groups:92,pairs:92});
  });

const dir = [bspFixture('v214-trace'),bspFixture('v214-run')].find(d=>existsSync(d+'/history.jsonl') &&
  existsSync(d+'/visual-preview/diagnostic-collision.bci1'));
test('Model400 distinguishes altitude witnesses and preserves the 16 strict rejections',{skip:!dir},()=>{
  const {points,spans,hidden,active,hypothetical,contours} = inspectGeometry(dir);
  assert.equal(spans.length,16);
  assert.equal(hidden.length,3);
  assert.equal(points.length,31);
  assert.ok(points.every(p=>p.basePlanes.length>0));
  assert.equal(points.filter(p=>p.corner && p.level==='upper').length,7);
  assert.equal(points.filter(p=>p.corner && p.level==='base').length,9);
  assert.deepEqual(['base','upper','intermediate'].map(level=>points.filter(p=>p.level===level).length),
    [12,11,8]);
  const intermediate = points.filter(p=>p.level==='intermediate');
  const hits = field=>intermediate.filter(p=>p[field].some(r=>r.exact)).map(p=>p.id).sort((a,b)=>a-b);
  assert.deepEqual(hits('active'),[2837,2840,2842,2845,2898]);
  assert.deepEqual(hits('prefix'),[2836,2837,2840,2841,2842,2845,2898]);
  assert.deepEqual(hits('full'),[2837,2842,2845,2898,3814]);
  assert.ok(intermediate.every(p=>[...p.active,...p.prefix,...p.full].some(w=>w.exact && w.localDeltaMM===0)));
  const p = points.find(r=>r.id===3814);
  assert.ok(Math.abs(p.active[0].unroundedMM-0.007369139789)<1e-10);
  assert.equal(active.length,31);
  assert.deepEqual(active.filter(r=>!r.paired).map(r=>[r.a,r.b,r.wall]),
    [[2836,3814,'246/0'],[3814,3759,'246/0']]);
  assert.ok(hypothetical.every(r=>r.paired));
  assert.deepEqual(contours.tags,{untagged:767,groups:5863,pairs:5683});
  const {results} = contours;
  assert.equal(results.length,16);
  assert.equal(results.reduce((n,r)=>n+r.tested,0),3318);
  assert.equal(results.reduce((n,r)=>n+r.positive,0),25);
  assert.equal(results.flatMap(r=>r.original.compatible).length,100);
  assert.equal(results.filter(r=>r.original.compatible.length).length,11);
  for (const r of results) if (r.original.compatible.length)
    assert.ok(r.original.maxUsed<r.originalSize);
  assert.equal(results.find(r=>r.id===2151).original.edgeOn,10);
  assert.deepEqual(contours.paired,[68,340,1069,2119,2122,2151]);
  assert.deepEqual(contours.spatial,[68,340,1069,2119,2122]);
  for (const id of contours.paired) {
    const h = results.find(r=>r.id===id).hypotheses[0];
    assert.deepEqual(new Set(h.tris.flat()),new Set(h.ids));
    assert.ok(h.changes.every(c=>c.unique));
    assert.ok(h.source.same && h.render.same);
    assert.deepEqual(h.same3D,[id!==2151,id!==2151]);
  }
});
