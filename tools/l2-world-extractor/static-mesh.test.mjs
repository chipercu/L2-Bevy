import {clientFile} from "../../scripts/client-sources.mjs";
import test from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";
import {actorTags,inventory,loadInventory,inspectorData,scanMap} from "./static-mesh.mjs";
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

const names=["None","StaticMesh","Location","Vector","Rotation","Rotator","DrawScale","Unknown"];
const frame=Buffer.from("8282ffffffffffffffff0000000081","hex");
const float=v=>{const b=Buffer.alloc(4);b.writeFloatLE(v);return [...b];};
const location=[2,0x3a,3,...float(1),...float(-2),...float(3)];
const parse=(bytes,size=bytes.length)=>actorTags(Buffer.from(bytes),names,{classRef:-2,offset:0,size});

test("bounded state frame and tags preserve signed refs, unknown payloads and absent transforms",()=>{
  const row=parse([...frame,1,5,129,...location,7,0x09,42,0]);
  assert.deepEqual(row.location,[1,-2,3]);
  assert.equal(row.meshRef,-1);
  assert.equal(row.drawScale,null);
  assert.equal(row.drawScale3D,null);
  assert.equal(row.rotation,null);
  assert.equal(row.tags.at(-1).rawHex,"2a");
  assert.equal(row.tags.at(-1).decoded.kind,"unsupported");
  assert.equal(parse([...frame,...location,1,5,0,0]).meshRef,0);
  assert.equal(parse([...frame,...location,0]).meshRef,null);
  const rotation=Buffer.alloc(12);rotation.writeInt32LE(-12345,4);
  const rotated=parse([...frame,...location,4,0x3a,5,...rotation,6,0x24,...float(0.5),0]);
  assert.deepEqual(rotated.rotation,[0,-12345,0]);
  assert.equal(rotated.drawScale,0.5);
});
test("reject truncated, ambiguous and malformed actor data",()=>{
  const bytes=[...frame,...location,0];
  for(let i=0;i<bytes.length;i++)assert.throws(()=>parse(bytes,i));
  for(const broken of [[0,...bytes.slice(1)],[...bytes,0],
    [...frame,...location,...location,0],[...frame,0],
    [...frame,...location,6,0x24,...float(NaN),0],
    [...frame,...location,1,0x15,1,1,0]])assert.throws(()=>parse(broken));
});

const map={file:"region.unr",package:"region",sha256:"region-hash",exports:[],issues:[],
  imports:[{path:"Trees.Group.Elm",classPackage:"Engine",className:"StaticMesh",outer:-2}]};
const model={file:"trees.usx",package:"trees",sha256:"trees-hash",imports:[],
  exports:[{ref:1,path:"trees.group.elm",classPath:"Engine.StaticMesh",classRef:-1}]};
const actors=[-1,-1,-2,0,null].map((meshRef,i)=>({levelIndex:i,name:"Actor"+i,ref:i+1,meshRef,instanceRef:null,location:[0,0,0]}));
const region=(packages)=>inventory([{p:map,actors,levelRef:6}],packages).regions[0];
test("identity, missing packages, duplicate paths, invalid imports and class mismatch",()=>{
  const r=region([model]);
  assert.equal(r.summary.resolved,2);
  assert.notEqual(r.actors[0].id,r.actors[1].id);
  assert.equal(r.models.length,4);
  assert.deepEqual(r.actors.map(a=>a.status),["external","external","invalid","null","absent"]);
  assert.equal(region([]).actors[0].status,"missing-package");
  assert.equal(region([model,model]).actors[0].status,"ambiguous-package");
  assert.equal(region([{...model,exports:[]}]).actors[0].status,"missing-object");
  assert.equal(region([{...model,exports:[...model.exports,...model.exports]}]).actors[0].status,"ambiguous-object");
  assert.equal(region([{...model,exports:[{...model.exports[0],classPath:"Engine.Texture"}]}]).actors[0].status,"class-mismatch");
  const rows=rowsFor(r);
  assert.equal(rows[0].path,"Trees.Group.Elm");
  assert.equal(rows[0].mesh,rows[1].mesh);
  assert.equal(rows[2].found,false);
});
test("screen picks use CSS distance and depth for coincident projections",()=>{
  const markers=[{x:12,y:10,row:1,depth:10},{x:12,y:10,row:2,depth:2},{x:16,y:10,row:3,depth:1}];
  assert.equal(pickMarker(markers,13,10),2);
  assert.equal(pickMarker(markers,16,10),3);
  assert.equal(pickMarker(markers,26,10),null);
});
const skip=![clientFile("Maps/17_22.unr"),clientFile("Maps/17_23.unr"),clientFile("StaticMeshes/GL_V_S.usx"),
  clientFile("StaticMeshes/FX_E_S.usx"),clientFile("StaticMeshes/gludio_tree_S.usx")].every(f=>fs.existsSync(f));
test("two original Level arrays match every actor and preserve source properties",{skip},()=>{
  const report=loadInventory(".");
  const stable=JSON.stringify(report);
  assert.equal(JSON.stringify(loadInventory(".")),stable);
  const [a,b]=report.regions;
  compareLandmarks(a);
  assert.deepEqual(a.summary,{actors:1933,inLevel:1933,located:1933,resolved:a.summary.resolved,invalid:0,instances:1658});
  assert.deepEqual(b.summary,{actors:473,inLevel:473,located:473,resolved:b.summary.resolved,invalid:0,instances:351});
  assert(a.summary.resolved>=365&&b.summary.resolved>=122);
  assert.deepEqual([a.models.length,b.models.length],[310,55]);
  assert.equal(new Set(report.regions.flatMap(r=>r.actors.map(x=>x.id))).size,2406);
  const known=report.regions.flatMap(r=>r.models.filter(m=>m.target&&
    ["gludio_tree_s.usx","gl_v_s.usx","fx_e_s.usx"].includes(m.target.file.toLowerCase())));
  assert.equal(new Set(known.map(m=>m.target.path)).size,62);
  assert.equal(a.actors.filter(x=>x.rotation!==null).length,1628);
  assert.equal(b.actors.filter(x=>x.rotation!==null).length,422);
  assert.equal(a.actors.filter(x=>x.drawScale3D!==null).length,40);
  assert(!/rawHex|frameHex|"tags"/.test(JSON.stringify(inspectorData(report))));
  for(const [region,moved,zero] of [[a,12,3118],[b,0,550]]){
    const tag=(actor,name)=>actor.tags.find(t=>t.name===name)?.decoded?.value??null;
    const mismatch=region.actors.filter(x=>!tag(x,"ColLocation")||
      x.location.some((n,i)=>n!==tag(x,"ColLocation")[i]));
    assert.equal(mismatch.length,moved);
    assert.deepEqual(region.actors.filter(x=>placementIssue(x)).map(x=>x.ref),[zero]);
    for(const x of region.actors){
      assert.deepEqual(x.rotation,tag(x,"SwayRotationOrig"));
      assert.equal(x.prePivot,null);
      assert.equal(x.drawScale,tag(x,"DrawScale"));
      assert.deepEqual(x.drawScale3D,tag(x,"DrawScale3D"));
    }
  }
  assert.equal(a.actors.filter(x=>x.drawScale3D?.some(n=>n<0)).length,15);
  assert.equal(a.actors.filter(x=>x.drawScale3D&&x.drawScale!==null).length,16);
  const raw=fs.readFileSync(clientFile("Maps/17_22.unr"));
  assert.throws(()=>scanMap(raw.subarray(0,100),"17_22.unr"));
});

test("18_16 retains source pivots and never previews them as origin pivots",{
  skip:skip||!fs.existsSync(clientFile("Maps/18_16.unr"))
},()=>{
  const {actors}=scanMap(fs.readFileSync(clientFile("Maps/18_16.unr")),"18_16.unr");
  const cases=actors.filter(a=>a.levelIndex!==null&&a.prePivot);
  assert.equal(cases.length,8);
  for(const actor of cases){
    assert.match(placementIssue(actor),/PrePivot/);
    assert.deepEqual(actor.prePivot,actor.tags.find(t=>t.name==="PrePivot").decoded.value);
  }
  const reflected=cases.find(a=>a.ref===80);
  assert.deepEqual(reflected.prePivot,[0,-400,0]);
  assert.equal(placementCommand(reflected),"static-preview:show|4,14899,0|0.5|-0.5,1,1|0,-400,0");
  assert.deepEqual(cases.find(a=>a.ref===752).prePivot,[0,0,50]);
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

function compareLandmarks(region){
  const actor=ref=>region.actors.find(a=>a.ref===ref);
  const pathOf=a=>region.models.find(m=>m.ref===a.meshRef).path;
  // Recover the local position of the same nested door frame from three
  // independent pairs of source origins. No mesh bounds are used here.
  const local=[[466,802],[438,2199],[459,6914]].map(([building,door])=>{
    const a=actor(building),b=actor(door);
    assert.equal(pathOf(a),"GL_V_S.GL_Azit01_out_body");
    assert.ok(pathOf(b).endsWith(".H_Frame_01"));
    const [x,y,z]=b.location.map((v,i)=>v-a.location[i]);
    const yaw=a.rotation[1]*Math.PI/32768;
    return [(x*Math.cos(yaw)+y*Math.sin(yaw))/(a.drawScale3D?.[0]??1),
      y*Math.cos(yaw)-x*Math.sin(yaw),z];
  });
  for(const p of local.slice(1)){
    assert.ok(Math.hypot(...p.map((x,i)=>x-local[0][i]))<4);
    assert.ok(Math.abs(p[0]+local[0][0])>100);
  }
  const a=actor(850),b=actor(6686);
  assert.equal(pathOf(a),pathOf(b));
  assert.deepEqual(a.rotation,b.rotation);
  const dy=b.location[1]-a.location[1],dz=b.location[2]-a.location[2];
  assert.ok(Math.abs(dz+dy*Math.tan(a.rotation[2]*Math.PI/32768))<1.1);
}

test("scene placement identity is independent of map selection and list filters",()=>{
  const rows=["17_22","17_23"].flatMap(id=>rowsFor({
    map:{file:id+".unr"},models:[],actors:[{ref:434,levelIndex:1,status:"missing-package"}]
  }));
  assert.deepEqual(rows.map(r=>r.instanceId),["00110016000001b2","00110017000001b2"]);
});
