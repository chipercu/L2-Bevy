import test from 'node:test';
import assert from 'node:assert/strict';
import {recordStudioLog,readStudioLogs} from './studio-logs.mjs';
test('log accepts BSP and export events with monotonically increasing cursors',()=>{
 const first=readStudioLogs().lastId;
 recordStudioLog('BSP','compile started\\n','bsp-compile');
 recordStudioLog('EXPORT','1/2\\n','textures');
 const result=readStudioLogs(first);
 assert.equal(result.entries.length,2);
 assert.equal(result.entries[0].source,'BSP');
 assert.equal(result.entries[1].source,'EXPORT');
 assert.equal(readStudioLogs(result.entries[0].id).entries[0].source,'EXPORT');
 assert.deepEqual(readStudioLogs(result.lastId).entries,[]);
 assert.throws(()=>readStudioLogs(-1),/cursor/);
});
test('large compiler stream is bounded and paginated without skipping events',()=>{
 const cursor=readStudioLogs().lastId;
 recordStudioLog('BSP','x'.repeat(280_000),'bsp-compile');
 const first=readStudioLogs(cursor);
 assert.equal(first.truncated,true);
 assert(first.entries.length>0);
 let seen=0,id=cursor;
 while(true){
  const page=readStudioLogs(id);
  if(!page.entries.length)break;
  assert(page.entries[0].id>id);
  id=page.entries.at(-1).id;
  seen+=page.entries.length;
  assert(seen<1000);
 }
 assert.equal(id,readStudioLogs().lastId);
});
