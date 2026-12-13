import test from 'node:test';
import assert from 'node:assert/strict';
import {benchmarkHttp} from './benchmark-l2pack-http.mjs';
test('HTTP benchmark counts actual requests and payload bytes',async()=>{
 const r=await benchmarkHttp({count:4,bytes:32,latencyMs:0,rounds:2});
 assert.equal(r.samples.length,4);
 for(const s of r.samples){
  assert.equal(s.requests,s.mode==='blobs'?4:1);
  assert.equal(s.payloadBytes,s.mode==='blobs'?128:336);
  assert.ok(Number.isFinite(s.elapsedMs)&&s.elapsedMs>=0);
 }
 await assert.rejects(benchmarkHttp({count:0}),/Invalid/);
});
