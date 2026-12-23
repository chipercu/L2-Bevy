import {test,assert} from './harness.js';
import {importantLog} from '../../tools/l2-world-extractor/log-summary.mjs';
import {candidates,compareFrames,crossing,difference,sightline} from '../../tools/l2-world-extractor/legacy/bsp-visibility-math.mjs';

test('short summary keeps the diagnostic outcome but removes repetitive CSG brush progress',()=>{
 const full=[
  '[BSP] Prepared 292 experimental brushes',
  '[BSP] Validated 292 brushes / 8cf6',
  '[BSP] CSG brush 125 order 1 Subtract: 0 -> 0 polygons',
  '[BSP] CSG brush 296 order 3 Union: 0 -> 6 polygons',
  '[BSP] Source occupancy mismatch: brush 200 face 1',
  '[BSP] Source occupancy face audit: verified 2095, ambiguous 0, mismatched 2',
  '[BSP] V125 visual preview: kept 9246, removed 294',
  '[BSP] V122 canonical collision candidate: vertices 4818, triangles 9540',
  '[BSP] V176 diagnostic chunk package written; cell size 128m',
  '[BSP] Error: "contact collision precision loss"',
  '[BSP] Strict compiler pass: false',
 ].join('\n');
 const out=importantLog(full);
 assert.match(out,/Prepared 292/);
 assert.match(out,/occupancy mismatch/);
 assert.match(out,/diagnostic chunk package written/);
 assert.match(out,/precision loss/);
 assert.match(out,/Strict compiler pass: false/);
 assert.doesNotMatch(out,/CSG brush 125/);
 assert.equal(full.split('\n').length,11);
});

test('summary is bounded and retains newest relevant lines',()=>{
 const all=Array.from({length:200},(_,i)=>'warning: item '+i).join('\n');
 const result=importantLog(all,5);
 assert.match(result,/Показаны последние 5 из 200/);
 assert.match(result,/item 199/);
 assert.doesNotMatch(result,/item 0\n/);
 assert.throws(()=>importantLog(1),/text/);
 assert.throws(()=>importantLog('x',0),/limit/);
});

test('handoff keeps strict topology and both f32 failure counts', () => {
  const lines = [
    'rebuilt boundary: polygons 2101, invalid 0, missing reverse 0, repeated 6',
    'V21 topology: open edges 0, unbalanced edges 0, unmatched incidence 0, balanced contacts 3',
    'V41 f32 collision precision: collapsed triangles 294',
    'V190 f32 orientation: reversed or orthogonal triangles 11',
  ];
  assert.equal(importantLog(lines.join('\n')), lines.join('\n'));
});

test('two-sided portal ray orders hits, stops at depth and counts a fan diagonal once',()=>{
  const quad=(id,z,portal)=>({id,portal,vertices:[[-1,-1,z],[1,-1,z],[1,1,z],[-1,1,z]]});
  const eye=[0,0,0], target=[0,0,2];
  const blocks=[quad(2,2,true),quad(4,5,true),quad(3,3,false),quad(1,1,true),quad(0,-1,true)];
  assert.deepEqual(sightline(eye,target,blocks),{portals:[1,2],wall:3});
  assert.equal(crossing(eye,target,blocks[0].vertices.slice(0,3).reverse()),1);
  assert.equal(crossing(eye,[1,0,0],blocks[0].vertices),null);
  assert.equal(crossing(target,target,blocks[0].vertices),null);
});

test('a surface substitution is visible even when the opaque footprint is identical',()=>{
  const a=[50,0,0,255, 0,0,0,255], b=[0,20,0,255, 0,0,0,255];
  assert.deepEqual(difference(a,b),{changed:1,lost:0,gained:0,drawn:1});
  assert.deepEqual(difference(a,[0,0,0,255, 0,10,0,255]),{changed:2,lost:1,gained:1,drawn:1});
  const frames=['v-open','v-neighbors','v-open'].map(name=>({name}));
  const shots=new Map([[0,a],[1,b],[2,b]]);
  assert.throws(()=>compareFrames(frames,shots),/Unstable/);
  shots.set(2,a);
  assert.equal(compareFrames(frames,shots)[1].changed,1);
  assert.throws(()=>compareFrames([frames[0]],new Map([[0,[0,0,0,255]]])),/Blank/);
});

test('reject triangles beyond each frustum plane but retain a triangle surrounding the view',()=>{
  const triangle=(x,y,z,r=0.01)=>[x-r,y-r,z,x+r,y-r,z,x,y+r,z];
  const count=(...positions)=>candidates({positions,indices:[0,1,2]},[0,0,0],[0,0,-1],0.1);
  for (const p of [[0,0,-0.05],[0,0,1],[1,0,-1],[-1,0,-1],[0,0.7,-1],[0,-0.7,-1]])
    assert.equal(count(...triangle(...p)),0);
  assert.equal(count(...triangle(0,0,-1,10)),1);
  assert.equal(count(...triangle(0,0,-0.1)),1);
  const outside=[{name:'test-single',outside:true}];
  assert.equal(compareFrames(outside,new Map([[0,[0,0,0,255]]]))[0].drawn,0);
  assert.throws(()=>compareFrames(outside,new Map([[0,[0,0,1,255]]])),/Unexpected coverage/);
});

// Chrome parses the entire module before resolving imports. Stop before evaluation.
async function parseOnly(source){
 const blob=new Blob(['import "__syntax_check__";\n',source],{type:'text/javascript'});
 const url=URL.createObjectURL(blob);
 try{await import(url)}finally{URL.revokeObjectURL(url)}
}

test('Chrome parses BSP visibility runner and extractor UI',async()=>{
 await assert.rejects(parseOnly('const ='),SyntaxError);
 for(const file of ['tools/bsp-visibility-browser.mjs','tools/l2-world-extractor/web/app.js']){
   const response=await fetch('../../'+file);
   assert.equal(response.status,200);
   await assert.rejects(parseOnly(await response.text()),/__syntax_check__/);
 }
});
