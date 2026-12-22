import test from 'node:test';
import assert from 'node:assert/strict';
import {bindingEvidence,invalidUsage,classify,compareCorners} from './usx-uv-diagnostics.mjs';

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

test('corner comparison rejects ambiguous or incomplete evidence and reports conflicting UVs',()=>{
  const tail=Buffer.alloc(5+2*84+9),stream=Buffer.alloc(4*24),uv=Buffer.alloc(32);
  const indices=Buffer.from([0,0,1,0,2,0,0,0,2,0,3,0]);
  const run=()=>compareCorners(tail,1000,stream,indices,uv);
  tail.writeUInt32LE(991);tail[4]=2;tail[173]=8;
  uv.writeFloatLE(NaN);
  for(let i=0;i<4;i++)stream.writeFloatLE(i,24*i);
  for(const [at,ids] of [[5,[0,2,3]],[89,[0,1,2]]]){
    ids.forEach((id,j)=>tail.writeFloatLE(id,at+j*12));
    tail.writeUInt32LE(1,at+36);
  }
  uv.copy(tail,45,0,8);
  tail.writeFloatLE(1,89+48);
  assert.deepEqual(run(),{faces:2,invalid:2,repeated:1,nonFinite:1,validChanged:1,conflictingVertices:1});
  for(const offset of [0,4,5,41,173]){
    tail[offset]^=1;
    assert.equal(run(),null);
    tail[offset]^=1;
  }
  tail.copy(tail,89,5,41);
  assert.equal(run(),null);
  assert.equal(compareCorners(Buffer.alloc(0),0,stream,indices,uv),null);
});

test('binding evidence keeps absent exports separate from unsupported graphs',()=>{
  const a={id:'a',path:'A.Main',links:[{targetId:'b',path:'A.Env'}]};
  const b={id:'b',path:'A.Env',ir:{tags:[{name:'TexCoordSource',value:10}]},
    links:[{targetId:'a',path:'A.Main'}]};
  const paths=new Map([['a.main',a],['dup.x',null]]);
  const byId=new Map([['a',a],['b',b]]);
  const inspect=p=>bindingEvidence(p,paths,byId,()=> 'absent-in-utx');
  assert.deepEqual(inspect('A.Main'),{status:'graph-review',unresolved:[],
    coordinates:[{path:'A.Env',value:10}]});
  assert.equal(inspect('Dup.X').status,'ambiguous-registry');
  b.links.push({path:'B.Missing'});
  assert.deepEqual(inspect('A.Main').unresolved,[
    {from:'A.Env',path:'B.Missing',status:'absent-in-utx'}]);
  assert.equal(inspect('B.Missing').unresolved[0].from,null);
});
