import test from 'node:test';
import assert from 'node:assert/strict';
import {benchmarkFrames,frameOptions,runOptions,statistics,summarizeRun} from './diagnostic-client.mjs';

const {samples:sampleCount}=frameOptions([]);

test('duration needs an explicit timed run, bounded to 1–60 minutes',()=>{
  assert.deepEqual(runOptions([]),{serve:false,bench:false,durationMs:0});
  assert.deepEqual(runOptions(['--bench','--minutes=30','--serve']),
    {serve:true,bench:true,durationMs:1800000});
  for (const opts of [['--minutes=10'],['--bench','--minutes=0'],['--bench','--minutes=61'],
    ['--serve','--serve'],['--bench','--minutes=1','--minutes=2']])
    assert.throws(()=>runOptions(opts));
});

test('nearest-rank statistics include stalls and use total elapsed time for throughput',()=>{
  const ticks=Array.from({length:101},(_,i)=>10*i);
  ticks[100]=1990;
  assert.deepEqual(statistics(ticks,100),
    {count:100,elapsedMs:1990,updatesPerSecond:100000/1990,p50:10,p95:10,p99:10,max:1000,over33:1});
  for (const values of [[0,1],[0,1,1],[0,1,-1],[0,NaN,2],[0,1,Infinity]])
    assert.throws(()=>statistics(values,2));
});

test('reverse order repeats all modes and excludes empty controls',()=>{
  const views=['portal0','portal1247'].flatMap(view=>['open','single','split'].map(mode=>({name:view+'-'+mode})));
  const frames=benchmarkFrames(views);
  assert.equal(frames.length,12);
  assert.deepEqual(frames.slice(0,6).map(f=>f.name.split('-')[1]),['open','single','split','split','single','open']);
  assert.throws(()=>benchmarkFrames(views.slice(1)),/Missing/);
  views[2].outside=true;
  assert.throws(()=>benchmarkFrames(views),/Missing/);
});

test('missing telemetry, hidden page, black and unstable frames invalidate timings',()=>{
  const frames=[{name:'a'},{name:'a'}];
  const shots=new Map([[0,Buffer.from([0,8,0,255])],[1,Buffer.from([0,8,0,255])]]);
  const data={ticks:Array.from({length:sampleCount+1},(_,i)=>i*20),
    heapBytes:65536,device:{backend:'BrowserWebGpu'},interrupted:false};
  const metadata=new Map([[0,data],[1,data]]);
  const run=()=>summarizeRun(frames,shots,metadata);
  assert.equal(run()[0].updatesPerSecond,50);
  shots.get(1)[1]=0;
  assert.throws(run,/pixels/);
  shots.get(1)[1]=1;
  assert.throws(run,/Unstable/);
  metadata.set(1,{...data,interrupted:true});
  assert.throws(run,/interrupted/);
  metadata.delete(1);
  assert.throws(run,/metadata/);
});
