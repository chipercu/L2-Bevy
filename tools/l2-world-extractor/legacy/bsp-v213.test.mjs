import {clientFile} from "../../../scripts/client-sources.mjs";
import {bspFixture} from './bsp-research-path.mjs';
import assert from 'node:assert/strict';
import {existsSync} from 'node:fs';
import test from 'node:test';
import {inspectOwners,measureOwner} from './bsp-v213.mjs';

const tri = (x,s=100)=>[[x,0],[x+s,0],[x,s]];
const toMetres = mesh=>mesh.map(t=>t.map(p=>p.map(v=>v/100)));
const block = (...meshes)=>({options:meshes.map((mesh,id)=>({id,mesh})),fan:0,probes:1});
const a = tri(0), b = tri(100), c = tri(200);

test('fixed neighbours mask part of a disputed region without double counting',()=>{
  const small = tri(0,50);
  const result = measureOwner([small,small],[block([b],[a,b])],toMetres([a,b]));
  assert.equal(result.maskedByFixed,0.125);
  assert.equal(result.variable,0.375);
  assert.equal(result.best.common,1);
  assert.equal(result.best.difference,0);
  assert.equal(result.omitted.difference,0.875);
  assert.equal(result.worst.onlyV198,0.375);
  assert.equal(result.worst.onlyModel,0);
});

test('two disputed nodes combine as unions and can hide each other',()=>{
  const r = measureOwner([],[block([a],[b]),block([a,b],[a,b,c])],toMetres([a,b,c]));
  assert.equal(r.combinations,4);
  assert.equal(r.distinct,2);
  assert.equal(r.maskedByOtherBlocks,1);
  assert.equal(r.variable,0.5);
  assert.equal(r.best.difference,0);
  assert.equal(r.worst.difference,0.5);
});

test('pointwise lower bound can be unattainable by a single layout',()=>{
  const r = measureOwner([],[block([a],[b])],toMetres([a,b,c]));
  assert.equal(r.invariant.onlyV198,0.5);
  assert.equal(r.best.variableError,0.5);
  assert.equal(r.best.difference,1);
  assert.equal(r.worst.difference,1);
});

test('sub-UE shifts survive the local metre conversion in either direction',()=>{
  const shift = 1/1024, width = 100;
  const r = measureOwner([],[block([a],[b])],toMetres([tri(shift)]));
  const expected = (width*shift-shift**2/2)/10000;
  assert.ok(Math.abs(r.fan.onlyModel-expected)<1e-16);
  assert.ok(Math.abs(r.fan.onlyV198-expected)<1e-16);
});

test('shell has no comparison, missing BCI1 and unknown variants fail closed',()=>{
  const shell = measureOwner([],[block([a],[b])],null);
  assert.equal(shell.best,undefined);
  assert.equal(shell.variable,1);
  assert.throws(()=>measureOwner([],[],null),/Missing contour/);
  assert.throws(()=>measureOwner([],[block([a])],[]),/Missing reference/);
  assert.throws(()=>measureOwner([],[block([a])],toMetres([b])),/Missing V212/);
  assert.throws(()=>measureOwner([],[block([[[NaN,0],[1,0],[0,1]]])],null),/coordinate/);
});

const preview = ['v208-run','v208-trace','v203-trace'].map(p=>bspFixture(p+'/visual-preview'))
  .find(p=>existsSync(p+'/diagnostic-collision.bci1'));
const available = preview && [clientFile("Maps/17_22.unr"),'bsp-v188-test2.bundle/candidate.json',
  bspFixture('v199/out/myLevel.t3d'),clientFile("System-ru/Engine.u"),bspFixture('v199/L2Editor/Engine.u')].every(existsSync);
test('all V206 exclusions are accounted for, with V212 probes checked against entire faces',{skip:!available},()=>{
  const {totals:t,matched,shell,opposed} = inspectOwners(preview);
  assert.deepEqual([t.owners,t.nodes,t.model,t.v198],[10,45,159,76]);
  assert.equal(matched.reduce((n,r)=>n+r.combinations,0),58);
  assert.equal(matched.flatMap(r=>r.disputed).length,11);
  assert.deepEqual(shell.map(r=>r.key),['125/4','125/0','125/1','125/5']);
  assert.equal(shell.flatMap(r=>r.disputed).length,5);
  assert.ok(shell.every(r=>r.variable===0 && r.best===undefined));
  const joint = matched.find(r=>r.key==='317/5');
  assert.deepEqual(joint.disputed,[1107,1667]);
  assert.equal(joint.distinct,21);
  assert.deepEqual(matched.filter(r=>r.maskedByFixed>0).map(r=>r.key),['132/4']);
  for (const r of matched) {
    assert.ok(r.sweepError<1e-10);
    assert.deepEqual(r.probes.ids,r.best.ids);
    for (const v of r.variants) {
      assert.ok(Math.abs(v.difference-r.invariant.difference-v.variableError)<1e-12);
      assert.ok(Math.abs(v.common+v.onlyV198-r.v198)<1e-12);
    }
  }
  assert.ok(Math.abs(t.variable+t.masked-0.034909231534407735)<1e-12);
  assert.ok(Math.abs(t.best.difference-48.69802711841918)<1e-10);
  assert.ok(t.fan.difference>t.best.difference && t.fan.difference<t.worst.difference);
  assert.deepEqual(opposed.peers.map(r=>r.peer).sort(),['169/5','239/5','246/5','304/5']);
  assert.deepEqual(opposed.opposed.slice(0,4),[0,0,0,0]);
  assert.ok(Math.abs(opposed.onlyV198-48.6608)<1e-10);
  assert.ok(Math.abs(opposed.remaining-0.0001093243123)<1e-10);
  assert.ok(opposed.peers.every(r=>Math.abs(r.sample.signedDistanceMM-1.240234375)<1e-8));
});
