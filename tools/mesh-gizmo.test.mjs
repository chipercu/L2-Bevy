import test from "node:test";
import assert from "node:assert/strict";
import {degrees,orientation,fieldPose,modify,rowId,validPose} from "../web/mesh-gizmo.mjs";

const base={position:[1,2,3],rotation:[0,0,0,1],scale:[-1,2,3]};
const values=a=>[...a.position,...a.rotation,...a.scale];

test("map and unsigned reference identify a single placement",()=>{
  assert.equal(rowId("17_22",4294967295),"00110016ffffffff");
  assert.notEqual(rowId("17_22",1),rowId("17_23",1));
});
test("world rotation and signed local scale preserve the other pose components",()=>{
  const next=modify(base,"move",1,-2);
  assert.deepEqual(next.position,[1,0,3]);
  const r=modify(next,"turn",1,Math.PI/2);
  assert.ok(Math.abs(r.rotation[1]-Math.SQRT1_2)<1e-9);
  const s=modify(r,"scale",0,Math.log(2));
  assert.deepEqual(s.scale,[-2,2,3]);
  assert.deepEqual(base.scale,[-1,2,3]);
  assert.equal(validPose(values(s),base),true);
  assert.deepEqual(modify(r,"turn",1,-Math.PI/2).rotation,[0,0,0,1]);
});
test("invalid or mirrored overrides never replace the source",()=>{
  for(const x of [0,1,NaN,Infinity,-1e-99,-1001]){
    assert.equal(validPose(values({...base,scale:[x,1,1]}),base),false);
  }
  assert.equal(validPose(values({...base,rotation:[0,0,0,0]}),base),false);
});

test("drag, cancel, undo and reload affect only the selected placement",async t=>{
  const {mountMeshGizmo}=await import("../web/mesh-gizmo.mjs");
  const storage=new Map(),events={};
  const listen=(name,f)=>{events[name]=f;};
  const fake={addEventListener:listen};
  const canvas={...fake,hasPointerCapture:()=>false};
  const bar={querySelector:()=>({}),querySelectorAll:()=>[]};
  const store={getItem:k=>storage.get(k),setItem:(k,v)=>storage.set(k,v)};
  for(const [key,value] of Object.entries({window:fake,localStorage:store,l2MeshEdits:[]})){
    const old=Object.getOwnPropertyDescriptor(globalThis,key);
    Object.defineProperty(globalThis,key,{value,configurable:true,writable:true});
    t.after(()=>{if(old)Object.defineProperty(globalThis,key,old);else delete globalThis[key];});
  }
  const ctx=new Proxy({},{get:()=>()=>{}});
  const edit=mountMeshGizmo({querySelector:()=>bar},canvas,()=>{},()=>{});
  const data=()=>({revision:"r",regions:[{chunks:[{origin:[0,0,0],instances:["a","b"].map(instanceId=>({
    instanceId,assetId:"shared",...structuredClone(base),position:[0,0,0]
  }))}]}]});
  const start=data();
  edit.snapshot(start,1);
  edit.choose("a");
  const e={pointerId:1,clientX:276,clientY:200,stopImmediatePropagation(){},preventDefault(){}};
  const drag=()=>{
    edit.paint(ctx,[1,0,0,0,0,1,0,0,0,0,1,0,0,0,0,1],400,400);
    edit.down(e,276,200);
    events.pointermove({...e,clientX:376});
  };
  drag();assert.deepEqual(edit.point("a"),[0.5,0,0]);
  events.pointercancel(e);assert.deepEqual(edit.point("a"),[0,0,0]);
  drag();events.pointerup(e);
  assert.deepEqual(edit.point("b"),[0,0,0]);
  assert.equal(storage.size,1);
  const restored=mountMeshGizmo({querySelector:()=>({ ...bar })},canvas,()=>{},()=>{});
  restored.snapshot(data(),2);
  assert.deepEqual(restored.point("a"),[0.5,0,0]);
  edit.action("undo");
  assert.deepEqual(edit.point("a"),[0,0,0]);
});

test("Euler YXZ round trips including vertical pitch and mirrored poses",()=>{
  for(const angles of [[0,90,0],[17,-112,37],[90,45,15],[-90,110,30],[148,12,-55]]){
    const q=orientation(angles),r=orientation(degrees(q));
    const dot=q.reduce((sum,v,i)=>sum+v*r[i],0);
    assert.ok(Math.abs(Math.abs(dot)-1)<1e-10);
  }
});
test("numeric edit changes one world coordinate without modifying the source",()=>{
  const e={origin:[100,200,300],original:base,a:base};
  const moved=fieldPose(e,"position",2,297.25);
  assert.deepEqual(moved.position,[1,2,-2.75]);
  assert.deepEqual(base.position,[1,2,3]);
  assert.equal(fieldPose(e,"scale",0,1),null);
  assert.equal(fieldPose(e,"scale",0,0),null);
  assert.equal(fieldPose(e,"position",1,NaN),null);
  assert.deepEqual(fieldPose(e,"scale",0,-2).scale,[-2,2,3]);
  assert.deepEqual(fieldPose(e,"rotation",1,90).rotation,orientation([0,90,0]));
});
