import {clientFile} from "../../../scripts/client-sources.mjs";
import {bspFixture} from './bsp-research-path.mjs';
import assert from 'node:assert/strict';
import {existsSync} from 'node:fs';
import test from 'node:test';
import {benchmarkFrames} from '../../diagnostic-client.mjs';
import {checkCaptures,checkReplay} from './bsp-v219.mjs';

test('both measurement and camera records must describe the same scene and WASM build',()=>{
  const frames=['portal0','portal1247'].flatMap(view=>['open','single','split']
    .map(mode=>({name:view+'-'+mode})));
  const scene={routes:[{zone:11}],triangles:10,frames};
  const input=plan=>({routes:scene.routes,triangles:10,
    device:{backend:'BrowserWebGpu'},wasmSHA256:'1'.repeat(64),
    comparisons:plan.map(({name})=>({name,drawn:12,lost:0,gained:0,changed:0})),
    timing:plan.map(({name})=>({name}))});
  const a=input(frames),b=input(benchmarkFrames(frames));
  assert.equal(checkCaptures(scene,a,b).length,2);
  assert.throws(()=>checkCaptures(scene,a,{...b,wasmSHA256:'2'.repeat(64)}),/builds/);
  assert.throws(()=>checkCaptures(scene,{...a,routes:[]},b),/scene/);
  assert.throws(()=>checkCaptures(scene,a,{...b,timing:b.timing.slice(1)}),/timing/);
  a.comparisons[0].drawn=0;
  assert.throws(()=>checkCaptures(scene,a,b),/capture/);
});

const dir=[bspFixture('v219-trace'),bspFixture('v217-trace'),bspFixture('v214-run')]
  .find(d=>existsSync(d+'/visual-preview/solid-owners.csv'));
test('a passing regression run retains the strict compiler refusal and the distinct installed asset',
  {skip:!dir || !existsSync(clientFile("Maps/17_22.unr")) || !existsSync(bspFixture('v199/out/myLevel.t3d')) ||
    !existsSync('assets/world/bsp/visual-preview/diagnostic-collision.bci1')},()=>{
    const report=checkReplay(dir);
    assert.equal(report.strictCompilePass,false);
    assert.equal(report.reason,'contact collision precision loss');
    assert.equal(report.installed.matchesReplay,false);
    assert.equal(report.installed.triangles,9540);
    assert.equal(report.replay.triangles,9548);
    assert.equal(report.replay.distinctIncidence,3);
    assert.equal(report.model400.excluded,16);
    assert.equal(report.model400.effectZoneConflicts,46);
  });
