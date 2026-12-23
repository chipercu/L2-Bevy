// V219 evidence for one private replay and one WebGPU build. This diagnostic
// cannot certify a release, even if all regression checks pass.
import {createHash} from 'node:crypto';
import {readFileSync,writeFileSync} from 'node:fs';
import {join} from 'node:path';
import {pathToFileURL} from 'node:url';
import {decodeMesh} from '../../bsp-webgpu-precision.mjs';
import {benchmarkFrames,statistics} from '../../diagnostic-client.mjs';
import {inspectPrecision} from './bsp-v217.mjs';
import {buildScene} from './bsp-v218.mjs';
import {inspectBounds} from './bsp-v218-zones.mjs';

const read=(dir,name)=>JSON.parse(readFileSync(join(dir,name)));
const hash=b=>createHash('sha256').update(b).digest('hex');
const same=(a,b)=>JSON.stringify(a)===JSON.stringify(b);

export function checkCaptures(scene,views,bench) {
  if (!/^[0-9a-f]{64}$/.test(views.wasmSHA256) || bench.wasmSHA256!==views.wasmSHA256 ||
      !views.device?.backend || !same(views.device,bench.device) ||
      views.agent!==bench.agent || !same(views.adapter,bench.adapter))
    throw Error('Different builds or browser devices');
  const timed=benchmarkFrames(scene.frames);
  for (const [report,plan] of [[views,scene.frames],[bench,timed]]) {
    if (!same(report.routes,scene.routes) || report.triangles!==scene.triangles ||
        report.comparisons.length!==plan.length) throw Error('Inconsistent scene');
    for (const [i,{name,outside}] of plan.entries()) {
      const r=report.comparisons[i];
      if (r.name!==name || ![r.changed,r.lost,r.gained,r.drawn].every(n=>Number.isInteger(n)&&n>=0&&n<=512*384)
          || r.lost+r.gained>r.changed || outside && r.drawn!==0 ||
          !outside && /-(open|split|single)$/.test(name) && !r.drawn)
        throw Error('Unexpected capture '+name);
    }
  }
  if (bench.timing.length!==timed.length || !bench.timing.every((r,i)=>r.name===timed[i].name))
    throw Error('Wrong timing sequence');
  return views.comparisons.filter(r=>r.name.endsWith('-neighbors') || r.name.endsWith('-split'))
    .map(({name,changed,lost,gained,onlyZ,onlyV198})=>({name,changed,lost,gained,onlyZ,onlyV198}));
}

export function timingSummary(dir,bench) {
  const all=[];
  for (let cycle=0;cycle<=(bench.cycle??0);cycle++) {
    const report=cycle===(bench.cycle??0)?bench:read(dir,'cycle-'+cycle+'.json');
    if (report.wasmSHA256!==bench.wasmSHA256 || !same(report.device,bench.device) ||
        report.agent!==bench.agent || !same(report.adapter,bench.adapter) ||
        !same(report.timing.map(r=>r.name),bench.timing.map(r=>r.name))) throw Error('Mismatched cycle');
    for (const [i,row] of report.timing.entries()) {
      const sample=read(dir,(cycle*report.timing.length+i)+'-timings.json');
      if (sample.interrupted!==false || sample.heapBytes!==row.heapBytes || !same(sample.device,bench.device) ||
          sample.agent!==bench.agent || !same(sample.adapter,bench.adapter) ||
          !same(row,{name:row.name,heapBytes:sample.heapBytes,...statistics(sample.ticks)}))
        throw Error('Timing mismatch '+row.name);
      all.push(row);
    }
  }
  const range=k=>[Math.min(...all.map(r=>r[k])),Math.max(...all.map(r=>r[k]))];
  const sum=k=>all.reduce((s,r)=>s+r[k],0);
  return {series:all.length,intervals:sum('count'),p50:range('p50'),p95:range('p95'),p99:range('p99'),
    max:range('max')[1],over33:sum('over33'),heapBytes:range('heapBytes')};
}

export function checkReplay(dir) {
  // V217 checks for the exact compiler refusal and pinned hashes before
  // reading the owner table. A changed outcome requires a new assessment.
  const {triangles,vertices,results,contacts,direct}=inspectPrecision(dir);
  const installed=readFileSync('assets/world/bsp/visual-preview/diagnostic-collision.bci1');
  const {indices,positions}=decodeMesh(Uint8Array.from(installed).buffer);
  const {effects,counts}=inspectBounds();
  return {
    strictCompilePass:false, reason:'contact collision precision loss',
    replay:{triangles,vertices,single:results.single.counts,split:results.split.counts,
      contactIntervals:contacts.length,distinctIncidence:contacts.filter(c=>c.hits.length!==c.original.length).length},
    installed:{sha256:hash(installed),triangles:indices.length/3,vertices:positions.length/3,
      matchesReplay:installed.equals(readFileSync(join(dir,'visual-preview','diagnostic-collision.bci1')))},
    model400:{triangles:direct.counts.same+direct.defects.length,excluded:direct.excluded,
      f32Defects:direct.defects.length,brushBounds:counts,
      effectZoneConflicts:effects.mismatches.filter(a=>a.zone!==a.hit.zone).length},
  };
}

if (process.argv[1] && import.meta.url===pathToFileURL(process.argv[1]).href) {
  const [dir,viewsDir,benchDir,out,...extra]=process.argv.slice(2);
  if (!out || extra.length) throw Error('Expected replay, view and benchmark directories and new report path');
  const scene=buildScene(join(dir,'visual-preview'));
  const views=read(viewsDir,'report.json'),bench=read(benchDir,'report.json');
  const comparisons=checkCaptures(scene,views,bench);
  const timing=timingSummary(benchDir,bench);
  const evidence=checkReplay(dir);
  const report={...evidence,wasmSHA256:bench.wasmSHA256,agent:bench.agent,
    adapter:bench.adapter,backend:bench.device.backend,
    comparisonSHA256:hash(JSON.stringify(views.comparisons)),comparisons,timing};
  writeFileSync(out,JSON.stringify(report,null,2),{flag:'wx'});
  console.log({strictCompilePass:report.strictCompilePass,reason:report.reason,
    comparisonSHA256:report.comparisonSHA256,timing});
}
