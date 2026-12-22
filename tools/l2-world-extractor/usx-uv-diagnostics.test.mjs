import test from 'node:test';
import assert from 'node:assert/strict';
import {invalidUsage,classify} from './usx-uv-diagnostics.mjs';

test('invalid UVs count unique referenced vertices per section and mesh',()=>{
  const indices=Buffer.from([0,0,1,0,1,0,1,0,2,0,0,0]);
  const sections=[0,1].map(slot=>({first:3*slot,faces:1,slot,material:{path:slot?'second':null}}));
  assert.deepEqual(invalidUsage([{channel:0,vertices:[1,2,3]}],indices,sections),[
    {channel:0,invalid:3,used:2,affected:[
      {slot:0,material:null,count:1},{slot:1,material:'second',count:2}
    ]}
  ]);
});

test('required partial UV and index overrun are distinct; unresolved slots remain visible',()=>{
  assert.deepEqual(classify([[1,10],[2,5]],[
    {need:1,hi:9},{need:2,hi:5},{need:0,hi:22},{need:'unknown',hi:8}
  ]),{status:'required',required:2,overruns:1,unknown:true});
  assert.equal(classify([[1,5]],[{need:'unsupported'}]).status,'unknown');
  assert.equal(classify([[1,5]],[{need:'texture'},{need:0}]).status,'no-explicit-use');
});
