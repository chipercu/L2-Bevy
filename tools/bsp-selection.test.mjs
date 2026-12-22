import {bspBase} from "../scripts/bsp-project.mjs";
import {test} from "node:test";
import assert from "node:assert/strict";
import {existsSync,readFileSync} from "node:fs";
import {ranges} from "./bsp-edit-index.mjs";
import {encodeDraft} from "../web/bsp-edit.mjs";
import {editorMesh,projection,axisVector,dragMM,selectGeometry,center,replay} from "../web/bsp-selection.mjs";

const base="17_22-v1-bf618e63c3ab2c7d";
const points=[[0,0,0],[1,0,0],[1,1,0],[0,1,0],[2,0,0],[2,1,0]];
const mesh={
  points,
  faces:[[0,1,2],[1,4,5],[0,2,3],[1,5,2]].map((vertices,i)=>({
    vertices,brush:9,polygon:i%2,key:"9/"+i%2
  })),
  polygons:new Map([["9/0",[0,2]],["9/1",[1,3]]]),
  brushes:new Map([[9,[0,1,2,3]]])
};
const select=(mode,p=[0.1,0.95])=>selectGeometry(mesh,0,mode,p,i=>points[i]);
test("rectangle excludes coplanar neighbors, even with interleaved triangle numbers",()=>{
  const face=select("face");
  assert.deepEqual(face.ids,[0,1,2,3]);
  assert.equal(face.edges.length,4);
  assert.ok(!face.edges.some(e=>e.includes(0)&&e.includes(2)));
  assert.deepEqual(center(points,face.ids),[0.5,0.5,0]);
  assert.equal(select("brush").ids.length,6);
  assert.deepEqual(select("vertex").ids,[3]);
  assert.deepEqual(select("edge").ids,[2,3]);
  assert.deepEqual(select("triangle").ids,[0,1,2]);
  assert.equal(selectGeometry(mesh,null,"face"),null);
});
test("one move per selection, with legacy corners, sharing and exact reset",()=>{
  const group=[0,select("face").ids,0,500,0];
  assert.equal(encodeDraft(base,{base,moves:[group]}),"bsp-edit:"+base+";0,v:0:1:2:3,0,500,0");
  const after=replay(mesh,[group,[2,1,1000,0,0],[1,3,0,0,10]]);
  assert.deepEqual(after[2],[2,1.5,0]);
  assert.deepEqual(after[1],[1,0.5,0.01]);
  assert.deepEqual(after[4],[2,0,0.01]);
  assert.deepEqual(replay(mesh,[]),points);
  for(const ids of [[],[0,0],[3,1],[4818],["1"],[1.1]])
    assert.throws(()=>encodeDraft(base,{base,moves:[[0,ids,1,0,0]]}));
});
test("screen displacement uses CSS pixels, depth, direction and snapping",()=>{
  const m=[1,0,0,0, 0,1,0,0, 0,0,0,-1, 0,0,1,0];
  const project=projection(m,800,600);
  const p=project([1,0,-2]);
  assert.deepEqual(p,[600,300,2]);
  assert.equal(project([0,0,1]),null);
  assert.deepEqual(axisVector(m,p,800,600,2),[100,0]);
  const y=axisVector(m,p,800,600,1);
  assert.equal(dragMM([100,-15],y,false),100);
  assert.equal(dragMM([0,16],y,true),-110);
  assert.equal(dragMM([300,200],[0,0],false),0);
});
test("index generation uses exact owner order and rejects missing IDs",()=>{
  const header="triangle,brush_ref,polygon_index\n";
  assert.deepEqual(ranges(header+"0,4,2\n1,4,2\n2,4,3\n",3),[[2,4,2],[1,4,3]]);
  assert.throws(()=>ranges(header+"1,4,2",1));
  assert.throws(()=>ranges(header+"0,4,2",2));
});
const path=bspBase(".")+"/diagnostic-collision.bci1";
test("installed V188 owner coverage and wrong revision refusal",{skip:!existsSync(path)},async()=>{
  const buffer=Uint8Array.from(readFileSync(path)).buffer;
  const model=await editorMesh(buffer,base);
  assert.equal(model.faces.length,9540);
  assert.equal(model.brushes.size,237);
  assert.equal(model.polygons.size,1187);
  assert.equal(model.faces[0].key,"78/0");
  assert.equal(model.faces[3].key,"78/1");
  new Uint8Array(buffer)[20]^=1;
  await assert.rejects(()=>editorMesh(buffer,base));
});
