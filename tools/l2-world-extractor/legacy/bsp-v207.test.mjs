import {clientFile} from "../../../scripts/client-sources.mjs";
import assert from 'node:assert/strict';
import {existsSync} from 'node:fs';
import test from 'node:test';
import {extract} from './bsp-direct.mjs';
import {inspectSaved,verifySections} from './bsp-saved-sections.mjs';
import {indexReplay,measureOpposed,summarizeOpposed} from './bsp-opposed.mjs';

const source = {origin:[0,0,0],nodes:[
  {p:[0,1,0,0],links:[-1,-1],pair:[0,2],leaves:[-1,12]},
]};
const triangle = z=>[[0,0,z],[2,0,z],[0,1,z]];
const own = {v:[triangle(0)],z:[]};
function measure(peers,original=[],onlyV198=1) {
  const faces = new Map([['1/0',own],...peers.map((t,i)=>[(i+2)+'/0',{v:[t]}])]);
  return measureOpposed(indexReplay(faces),'1/0',own,original,onlyV198,source);
}

test('opposed union is clipped by original geometry and counted once across peers',()=>{
  const other = triangle(0.0015).reverse();
  const m = measure([other,other],[[[0,0,0],[1,0,0],[0,0.5,0]]],0.75);
  assert.deepEqual(m.opposed,[0,0,0,0,0.75]);
  assert.deepEqual(m.peers.map(p=>p.area),[0.75,0.75]);
  const {signedDistanceMM,hits,stable} = m.peers[0].sample;
  assert.equal(signedDistanceMM,1.5);
  assert.deepEqual(hits.map(h=>h.zone),[0,2,2]);
  assert.equal(stable,true);
});

test('same winding, distant and tilted peers are excluded even with identical footprints',()=>{
  const tilted = triangle(0).reverse();
  tilted[0][2] = 0.0019;
  const m = measure([triangle(0),triangle(0.0021).reverse(),tilted]);
  assert.deepEqual(m.opposed,[0,0,0,0,0]);
  assert.equal(m.remaining,1);
});

test('zero-distance probe retains ambiguity across the two point-query rules',()=>{
  const m = measure([triangle(0).reverse()]);
  const {byOperation} = summarizeOpposed([m],[1,2].map(ref=>({ref,operation:'union'})));
  assert.equal(byOperation.union.largePeers,1);
  assert.equal(byOperation.union.ambiguous,1);
  assert.equal(m.peers[0].sample.stable,false);
});

test('signed distance follows the primary winding',()=>{
  const m = measure([triangle(-0.00004).reverse()]);
  assert.deepEqual(m.opposed,[0,1,1,1,1]);
  assert.equal(m.peers[0].sample.signedDistanceMM,-0.04);
});

const available = ['17_22','17_23'].every(m=>existsSync(clientFile("Maps/"+m+".unr")));
test('saved UE2 sections duplicate every ordered corner including rejected nodes',{skip:!available},()=>{
  const a = inspectSaved('17_22'), b = inspectSaved('17_23');
  assert.deepEqual([a.sections.length,a.nodes,a.corners],[59,2666,12716]);
  assert.deepEqual([b.sections.length,b.nodes,b.corners],[7,61,214]);
  assert.equal(a.exceptions.length,16);
  assert.equal(a.exceptions.reduce((n,e)=>n+e.pointIds.length,0),94);
  assert.equal(b.exceptions.length,0);
  assert.deepEqual(a.sections.filter(s=>s.firstWord!==s.nodes).map(s=>s.section),[38]);
});

test('refuse a changed position, normal, material, range or truncated section',{skip:!available},()=>{
  extract('17_23',undefined,(model,t)=>{
    for (const offset of [12908,12908+28]) {
      const data = Buffer.from(t.data);
      data.writeFloatLE(NaN,offset);
      assert.throws(()=>verifySections(model,{...t,data}),/Vertex mismatch/);
    }
    const ranges = t.ranges.map(r=>({...r}));
    ranges[0].start++;
    assert.throws(()=>verifySections(model,{...t,ranges}),/binding/);
    const surfaces = t.surfaces.map(s=>({...s,material:0}));
    assert.throws(()=>verifySections(model,{...t,surfaces}),/binding/);
    assert.throws(()=>verifySections(model,{...t,data:t.data.subarray(0,21598)}),/section end/);
  });
});
