import {bspFixture} from './bsp-research-path.mjs';
import assert from 'node:assert/strict';
import {existsSync} from 'node:fs';
import test from 'node:test';
import {parseLevel} from './bsp-t3d-audit.mjs';
import {indexReplay} from './bsp-opposed.mjs';
import {components,cells,possibleLeaves,inspectControl} from './bsp-v216-controls.mjs';
import {trial} from './bsp-v216-layers.mjs';
import {inspectCSG} from './bsp-v216.mjs';

test('UCC polygons without attributes and sparse transforms',()=>{
  const input = ['Begin Map','Begin Actor Class=Brush Name=Brush0','Begin Polygon',
    'Vertex 0.000000,0.000000,0.000000','Vertex 1.000000,0.000000,0.000000',
    'Vertex 1.000000,1.000000,0.000000','End Polygon','End Actor','End Map'].join('\n');
  const [actor] = parseLevel(input);
  assert.deepEqual(actor.polygons[0].attrs,{});
  assert.throws(()=>parseLevel(input.replace('Vertex 1.000000,1.000000,0.000000\n','')),/Invalid polygon/);
  assert.deepEqual(components('(Y=-2.5,Z=2)'),[0,-2.5,2]);
  assert.deepEqual(components(),[0,0,0]);
  for (const bad of ['(Y=1,Y=2)','(W=1)','(Z=NaN)']) assert.throws(()=>components(bad));
});

const partition = {p:[1,0,0,0],links:[-1,-1,-1],pair:[0,1],leaves:[-1,2]};
test('conservative support includes ties, crossing hulls and the whole probe radius',()=>{
  const zones = (x,r)=>possibleLeaves([partition],x.map(v=>[v,0,0]),r).map(h=>h.zone).sort();
  assert.deepEqual(zones([2,1],0.5),[1]);
  assert.deepEqual(zones([2,1],1),[0,1]);
  assert.deepEqual(zones([-1,1],0),[0,1]);
  assert.deepEqual(zones([0],0),[0,1]);
  assert.throws(()=>zones([1],-1));
});

test('a unit room distinguishes empty space and a second, disjoint subtraction',()=>{
  const axes = [[0,1],[0,1],[0,1]];
  const nodes = axes.flatMap((a,i)=>a.map((x,k)=>{
    const p = [0,0,0,0], id = 2*i+k;
    p[i] = k?-1:1;
    p[3] = x*p[i];
    return {...partition,p,links:[-1,id===5?-1:id+1,-1]};
  }));
  const first = {axes:[[2,3],[0,1],[0,1]]};
  assert.deepEqual(cells(nodes,[{axes}],first),{count:45,open:1,
    errors:{full:0,empty:44,firstSubtract:1,ignoreSubtract:1}});
  assert.throws(()=>cells([{...partition,p:[1,1,0,0]}],[{axes}],first),/Non axial/);
});

test('clipping distinguishes missing and matching footprints without counting peers twice',()=>{
  const t = z=>[[0,0,z],[2,0,z],[0,1,z]];
  const peer = t(0.003).reverse(), v = [t(0)];
  const index = indexReplay([['1/0',{v}],['2/0',{v:[peer]}],['3/0',{v:[peer]}]]);
  const z = [[[0,0,0],[1,0,0],[0,0.5,0]]];
  const {changes} = trial(index,'1/0',z,v,z);
  assert.deepEqual(changes[4],{removed:0,lost:0});
  assert.deepEqual(changes[5],{removed:0.75,lost:0.25});
  assert.deepEqual(trial(index,'1/0',v,v,v).changes[5],{removed:0,lost:1});
});

const dir = bspFixture('v216-ue2');
const preview = [bspFixture('v214-trace'),bspFixture('v214-run')].map(d=>d+'/visual-preview')
  .find(d=>existsSync(d+'/solid-owners.csv'));
const haveControls = existsSync(dir+'/Maps/Entry.unr');

test('saved UE2 controls preserve outer walls and omit only the shared interface',
  {skip:!haveControls},()=>{
    const entry = inspectControl(dir,'Entry'), sky = inspectControl(dir,'SkyLevel');
    assert.deepEqual([entry.walls,sky.walls],[6,10]);
    assert.deepEqual(entry.grid,{count:27,open:1,errors:{full:0,empty:26,firstSubtract:0,ignoreSubtract:1}});
    assert.deepEqual(sky.grid,{count:175,open:3,errors:{full:0,empty:172,firstSubtract:1,ignoreSubtract:3}});
    assert.deepEqual(sky.omitted.map(o=>[o.ref,o.face,o.value]),[[4,5,24534.5],[3,4,24534.5]]);
    assert.deepEqual(sky.sheets[0].sides,[{zone:1,leaf:0},{zone:1,leaf:1}]);
  });

test('Model400 keeps both sides of the 323/4 gap and has no zone change near Brush357',
  {skip:!haveControls || !preview},()=>{
    const {layers,region} = inspectCSG(dir,preview);
    assert.deepEqual(region.leaves,[{zone:2,leaf:830},{zone:2,leaf:533}]);
    assert.deepEqual(region.sheet.sides,[{zone:1,leaf:0},{zone:1,leaf:1}]);
    assert.equal(layers.keys,1122);
    const [four,eight] = layers.results.slice(4);
    assert.equal(four.affected,26);
    assert.ok(Math.abs(four.lost-0.00043296064)<1e-9);
    assert.equal(eight.worst.key,'323/4');
    assert.ok(Math.abs(eight.lost-66.182002)<1e-6);
    assert.equal(layers.control.gapMM,3.30810546875);
    assert.ok(Math.abs(layers.control.allFour-33.090785)<1e-6);
    assert.ok(Math.abs(layers.control.bothNative-33.0908)<1e-8);
  });
