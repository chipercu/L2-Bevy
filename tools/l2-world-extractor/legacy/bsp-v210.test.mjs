import {clientFile} from "../../../scripts/client-sources.mjs";
import {bspFixture} from './bsp-research-path.mjs';
import assert from 'node:assert/strict';
import {existsSync} from 'node:fs';
import test from 'node:test';
import {additions,crossing,inspectSplits,splitPaths,tileGap} from './bsp-v210.mjs';

test('only intervals common to every tiling survive a shared boundary',()=>{
  const pool = [0,1,2,3,4,5,6,7,8,9];
  const polygons = [{ids:[0,1,2,3]},{ids:[3,4,5,6]},{ids:[7,8,9]}];
  assert.deepEqual(tileGap(pool,0,10,polygons),[null,null,[7,10]]);
  assert.deepEqual(tileGap(pool,0,10,[{ids:[0,1,2]},...polygons.slice(1)]),
    [[0,3],[3,7],[7,10]]);
  assert.equal(tileGap(pool,0,10,[]),undefined);
  assert.equal(tileGap([2,0,1],0,3,[{ids:[0,1,2]}]),undefined);
  assert.equal(tileGap([0,1,2,3],0,4,[{ids:[0,1,2]}]),undefined);
});

test('closing segment keeps prepended points and flags reversals and overshoot',()=>{
  const p = [[0,0,0],[1,1,0],[2,0,0],[1,0,0],[1.5,0,0],[-1,0,0]];
  const rows = additions([3,4,5,0,1,2],[0,1,2],p);
  assert.deepEqual(rows.map(a=>[a.id,a.t,a.ordered,a.distanceUE]),
    [[3,0.5,true,0],[4,0.25,false,0],[5,1.5,false,1]]);
  assert.throws(()=>additions([0,1,2],[0,1,4],p),/Missing endpoint/);
  assert.throws(()=>additions([0,1,2],[0,0,2],p),/Zero length/);
});

test('only strict source edge crossings count, with final f32 rounding',()=>{
  const plane = [1,0,0,1], a = [0,0,0], b = [3,1,0], c = [1,1,1];
  assert.deepEqual(crossing(a,b,plane),[1,Math.fround(1/3),0]);
  assert.deepEqual(crossing(b,a,plane),crossing(a,b,plane));
  assert.equal(crossing(c,b,plane),null);
  assert.equal(crossing(c,[1,3,0],plane),null);
  assert.equal(crossing(a,[-1,0,0],plane),null);
});

test('third links are traversed but do not contribute a split plane',()=>{
  const nodes = [[1,-1,-1],[-1,-1,2],[-1,3,-1],[-1,-1,-1]].map(links=>({links}));
  assert.deepEqual(splitPaths(nodes),[[],[0],[0],[2,0]]);
  nodes[3].links[0]=1;
  assert.throws(()=>splitPaths(nodes),/Invalid node link/);
});

const available = [clientFile("Maps/17_22.unr"),'bsp-v188-test2.bundle/candidate.json',
  bspFixture('v199/out/myLevel.t3d'),clientFile("System-ru/Engine.u"),bspFixture('v199/L2Editor/Engine.u')].every(existsSync);
test('Model400 separates short sequences from actual node contours',{skip:!available},()=>{
  const {prefix:p,axisAligned,planes,counts,summary:s,issues} = inspectSplits();
  assert.deepEqual([p.anchors,p.inferred,p.unresolved,p.tail],[1624,1004,22,16]);
  assert.equal(p.gaps.filter(g=>g.status==='unmatched').length,4);
  assert.deepEqual(p.ranges[1602],[6527,6531]);
  assert.equal(axisAligned,2317);
  assert.deepEqual(planes.filter(p=>p.prefixMismatch===false).map(p=>p.id),
    [15,357,1422,1602,1613,1769,1779,2055]);
  assert.deepEqual(planes.filter(p=>p.liveMismatch && p.prefixMismatch).map(p=>
    [p.id,p.liveFirst,p.nearest.ancestor,p.nearest.distanceUE]),[
    [1189,2365,1173,0],[1204,2365,1173,0],[1218,2248,0,0],[1715,2248,0,0],
    [1922,1281,0,1/128],[2547,4242,2535,0]]);
  assert.deepEqual(planes.filter(p=>!p.liveMismatch).map(p=>p.id),[458]);
  assert.deepEqual(counts,{live:3853,sourceCorners:1481,incidentCorners:1481,
    incidentCuts:955,nonCorners:2372,nonCornerCuts:802});
  assert.deepEqual([s.occurrences,s.distinct,s.reused,s.cutHere,s.cornerHere],[1828,1682,1679,0,1]);
  assert.deepEqual([s.outOfOrder,s.within[1].count,s.maxUE],[6,1788,0.3046875]);
  assert.equal(issues.length,16);
  assert.ok(issues.every(i=>i.compared && i.live));
  assert.deepEqual(issues.filter(i=>!i.shorter).map(i=>i.node),[68,1107,1109,1666,1667,2122,2151]);
  assert.equal(issues.filter(i=>i.shorter==='cross').length,4);
});
