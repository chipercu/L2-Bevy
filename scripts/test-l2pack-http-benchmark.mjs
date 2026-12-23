import test from 'node:test';
import assert from 'node:assert/strict';
import {spawnSync} from 'node:child_process';
import path from 'node:path';
async function benchmarkHttp({count=128,bytes=4096,latencyMs=5,rounds=3,parallelism=6}){
 const args=['benchmark-http',...[count,bytes,latencyMs,rounds,parallelism].map(String)],input='';
 const result=spawnSync(path.resolve('.local/editor-tools/l2-build.exe'),args,{input,encoding:'utf8',windowsHide:true});
 if(result.status!==0)throw result.error||Error(result.stderr);
 return JSON.parse(result.stdout);
}
test('HTTP benchmark counts actual requests and payload bytes',async()=>{
 const r=await benchmarkHttp({count:4,bytes:32,latencyMs:0,rounds:2});
 assert.equal(r.samples.length,6);
 for(const s of r.samples){
  assert.equal(s.requests,s.mode==='pack'?1:4);
  assert.equal(s.payloadBytes,s.mode==='pack'?336:128);
  assert.ok(Number.isFinite(s.elapsedMs)&&s.elapsedMs>=0);
 }
 await assert.rejects(benchmarkHttp({count:0}),/Invalid/);
});
