import test from "node:test";import assert from "node:assert/strict";import {topology,inventory} from "./bsp-topology.mjs";
test("separate single surfaces, closed candidates and unmatched boundaries",()=>{
 const a=[0,0,0],b=[1,0,0],c=[0,1,0],d=[0,0,1];
 const faces=[[a,c,b],[a,b,d],[b,c,d],[c,a,d]].map(vertices=>({vertices}));
 assert.equal(topology(faces).classification,"closed-edge-candidate");
 assert.equal(topology(faces.slice(0,3)).classification,"requires-review");
 assert.equal(topology(faces.slice(0,1)).classification,"single-surface");
 assert.equal(topology([...faces,faces[0]]).classification,"requires-review");
 assert.equal(inventory([{ref:1,polygons:faces}]).counts["closed-edge-candidate"],1);
});
