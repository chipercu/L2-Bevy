import test from 'node:test';
import assert from 'node:assert/strict';
import {importantLog} from './log-summary.mjs';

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
