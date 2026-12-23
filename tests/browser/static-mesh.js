import {test,assert} from './harness.js';
import {nearbyModels,placementCommand,placementIssue} from "../../web/static-glb.mjs";
import {pickMarker,rowsFor} from "../../web/static-mesh.mjs";

test("preview keeps missing fields distinct from zero and rejects unsupported placement",()=>{
  const actor={rotation:[-392,4152,248],drawScale:1.5,drawScale3D:[-1,1,1],prePivot:null};
  assert.equal(placementCommand(actor),"static-preview:show|-392,4152,248|1.5|-1,1,1|");
  assert.equal(placementCommand({}),"static-preview:show||||");
  assert.equal(placementCommand({drawScale:0}),"static-preview:show||0||");
  assert.equal(placementIssue(actor),undefined);
  assert.match(placementIssue({drawScale:0}),/нулевой/);
  assert.match(placementIssue({drawScale3D:[1,0,1]}),/нулевой/);
  assert.match(placementIssue({prePivot:[0,1,0]}),/PrePivot/);
});

test("screen picks use CSS distance and depth for coincident projections",()=>{
  const markers=[{x:12,y:10,row:1,depth:10},{x:12,y:10,row:2,depth:2},{x:16,y:10,row:3,depth:1}];
  assert.equal(pickMarker(markers,13,10),2);
  assert.equal(pickMarker(markers,16,10),3);
  assert.equal(pickMarker(markers,26,10),null);
});

test("nearby preview keeps selected actor, resolves exact builds and reports skipped rows",()=>{
  const make=(ref,x)=>({point:[x,0,0],found:true,mesh:{target:{ref:5,packageHash:"usx"}},
    actor:{ref,levelIndex:ref,drawScale:null,rotation:null,drawScale3D:null,prePivot:null}});
  const anchor=make(70,0);
  const models=[{ref:5,packageHash:"other",assetId:"a",game:{bytes:100}},
    {ref:5,packageHash:"usx",assetId:"b",game:{bytes:100,surfaces:[{}]}}];
  const invalid=make(90,0);invalid.actor.drawScale=0;
  const missing=make(91,0);missing.found=false;
  const outside=make(92,0);outside.actor.levelIndex=null;
  const rows=[make(3,3),make(2,0),make(4,3.001),invalid,missing,outside,anchor];
  const plan=nearbyModels(anchor,rows,models,3);
  assert.deepEqual(plan.groups[0].instances.map(r=>r.actor.ref),[70,2,3]);
  assert.equal(plan.groups[0].model.assetId,"b");
  assert.deepEqual([plan.count,plan.invalid,plan.missing,plan.limited,plan.gray],[3,1,1,0,0]);
  const dense=nearbyModels(anchor,[...Array.from({length:40},(_,i)=>make(i,0)),anchor],models,10);
  assert.equal(dense.groups[0].instances[0],anchor);
  assert.deepEqual([dense.count,dense.limited],[32,9]);
  assert.throws(()=>nearbyModels(anchor,rows,models,Infinity),/радиус/);
  const big=make(99,0);big.mesh.target.ref=6;
  const capped=nearbyModels(anchor,[big,anchor],models.concat({ref:6,packageHash:"usx",assetId:"c",
    game:{bytes:16*1024*1024}}),10);
  assert.equal(capped.limited,1);
});

test("scene placement identity is independent of map selection and list filters",()=>{
  const rows=["17_22","17_23"].flatMap(id=>rowsFor({
    map:{file:id+".unr"},models:[],actors:[{ref:434,levelIndex:1,status:"missing-package"}]
  }));
  assert.deepEqual(rows.map(r=>r.instanceId),["00110016000001b2","00110017000001b2"]);
});
