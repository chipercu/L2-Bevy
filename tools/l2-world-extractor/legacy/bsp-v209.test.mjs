import {clientFile} from "../../../scripts/client-sources.mjs";
import {bspFixture} from './bsp-research-path.mjs';
import assert from 'node:assert/strict';
import {existsSync} from 'node:fs';
import test from 'node:test';
import {checkModel,closestLive,inspectCorners,matchEdge,nearestSegment} from './bsp-v209.mjs';

const a=[0,0,0], b=[0,2,0], c=[4,0,0], u=[0.015625,0,0], v=[0.015625,2,0];

test('mixed endpoints can come from opposite source winding',()=>{
  const mixed = matchEdge([a,v],[[a,b,c],[v,u,c]],0.015625);
  assert.deepEqual(mixed.choices,['early','late']);
  assert.deepEqual(mixed.source,[[a,b],[u,v]]);
  assert.equal(matchEdge([a,v],[[a,b,c],[v,u,c]],0.01),null);
  assert.deepEqual(matchEdge([a,b],[[a,b,c],[b,a,c]],0).choices,['both','both']);
});

test('nearby vertices must identify one whole edge on each side',()=>{
  assert.equal(matchEdge([a,b],[[a,c,b,v],[a,b,c]],0.001),null);
  assert.equal(matchEdge([a,b],[[a,b,c,u,v],[a,b,c]],0.02),null);
  assert.deepEqual(matchEdge([a,b],[[a,v,c],[u,v,c]],0.02).choices,['early','neither']);
});

test('segment distance includes the interior and clamps at endpoints',()=>{
  const model = {positions:[a,b],edges:new Map([['0/1',[{a:0,b:1}]]])};
  assert.equal(nearestSegment([1,0.5,0],model),1);
  assert.equal(nearestSegment([0,3,0],model),1);
  assert.throws(()=>nearestSegment(a,{...model,positions:[a,a]}),/Degenerate/);
});

test('live distance ignores unused bases and includes every tie',()=>{
  const points = {positions:[a,u,b,[2,0,0]],owners:[new Set([1]),new Set(),new Set([1]),new Set([1])]};
  const r = closestLive(points,{polygons:[],nodes:[]});
  assert.equal(r.minUE,2);
  assert.equal(r.pairs.length,2);
});

test('independent editor export must agree in both identity and ordered corners',()=>{
  const text = ['Begin Brush Name=Model1','Begin PolyList','Begin Polygon Link=0',
    ...[a,b,c].map(p=>'Vertex '+p.map(x=>x.toFixed(6)).join(',')),
    'End Polygon','End PolyList','End Brush'].join('\r\n');
  const actor = {name:'Brush1',polygons:[{attrs:{Link:'0'},vertices:[a,b,c]}]};
  checkModel(text,'Model1',actor);
  assert.throws(()=>checkModel(text,'Model2',actor),/header/);
  assert.throws(()=>checkModel(text.replace('2.000000','2.000001'),'Model1',actor),/polygons/);
});

const available = [clientFile("Maps/17_22.unr"),'bsp-v188-test2.bundle/candidate.json',
  bspFixture('v199/out/myLevel.t3d'),clientFile("System-ru/Engine.u"),bspFixture('v199/L2Editor/Engine.u')].every(existsSync);
test('Model400 contacts distinguish rounding, shared indices and finite edges',{skip:!available},()=>{
  const dir = bspFixture('v207-ucc/t3d');
  const r = inspectCorners(existsSync(dir)?dir:undefined);
  assert.deepEqual(r.points,{points:4398,live:3853,baseOnly:545});
  assert.equal(r.corners.total,2205);
  assert.equal(r.corners.counts.subtractFirst.incident,1800);
  assert.equal(r.corners.counts.candidate.incident,1796);
  assert.deepEqual(r.corners.witnesses.map(w=>w.ref),[78,78,78,78]);
  const faces = new Map(r.contacts.map(c=>[c.key,c.corners]));
  const corners = r.contacts.flatMap(c=>c.corners);
  assert.equal(corners.length,28);
  assert.ok(corners.every(c=>new Set(Object.values(c.rounded).map(v=>v.join())).size===1));
  assert.equal(corners.filter(c=>c.exact.candidate!==null).length,22);
  assert.deepEqual(faces.get('169/5').map(c=>c.anchors[0].delta[2]),[-0.1240234375,-0.1240234375,0,-0.1240234375]);
  assert.deepEqual(faces.get('272/3').map(c=>c.anchors[0]?.id),[4274,4270,undefined,4287]);
  assert.equal(faces.get('272/3')[2].nearestEdgeUE,15);
  assert.ok(!r.links.some(l=>l.edge==='3153/3199'));
  assert.ok(r.links.some(l=>l.edge==='3151/3198'));
  for (const row of r.edges) {
    assert.equal(row.eligible,1280);
    assert.equal(row.mixed.length,row.radius===0.02?2:5);
    assert.deepEqual(row.mixed.find(e=>e.ids.join()==='4279,4283').choices,['early','late']);
  }
  assert.equal(r.planes.varying,117);
  assert.equal(r.planes.first,2303);
  assert.equal(r.planes.exceptions.length,14);
  assert.equal(r.closest.minUE,0.25);
  assert.equal(r.closest.pairs.length,4);
  assert.ok(r.closest.pairs.every(p=>p.uses.some(o=>o.issue) && p.uses.some(o=>!o.issue)));
  assert.equal(r.closest.pairs.flatMap(p=>p.uses).filter(o=>o.issue).length,7);
});
