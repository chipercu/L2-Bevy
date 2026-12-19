import test from "node:test";
import assert from "node:assert/strict";
import {encodeDraft} from "../web/bsp-edit.mjs";

const base = "17_22-v1-0123456789abcdef";
test("BSP edit commands preserve ordering, sub-mm displacement and empty reset", () => {
  assert.equal(encodeDraft(base,{base,moves:[]}),"bsp-edit:"+base);
  const moves = [[4,3,0,0.0001,-3],[8,0,5,1,0]];
  assert.equal(encodeDraft(base,{base,moves}),"bsp-edit:"+base+";4,3,0,0.0001,-3;8,0,5,1,0");
});
test("Reject malformed files, different revisions and oversized drafts before enqueue", () => {
  assert.throws(()=>encodeDraft(base,{base:base+"1",moves:[]}));
  for (const row of [null, [], [1,1,0,0,0], [2,4,1,0,0], [1,0,Infinity,0,0],
    [0,3,"5",0,0], [-1,1,1,1,1], [1,2,10001,0,0], [3,2,4,5,6,7]])
    assert.throws(()=>encodeDraft(base,{base,moves:[row]}));
  assert.throws(()=>encodeDraft(base,{base,moves:Array(513).fill([1,1,0,0,1])}));
});
