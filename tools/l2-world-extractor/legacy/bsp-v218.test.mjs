import {clientFile} from "../../../scripts/client-sources.mjs";
import {bspFixture} from './bsp-research-path.mjs';
import assert from 'node:assert/strict';
import {existsSync} from 'node:fs';
import test from 'node:test';
import {buildScene,candidates,compareFrames,crossing,difference,sightline} from './bsp-v218.mjs';
import {inspectBounds,modelBounds,pointRegion} from './bsp-v218-zones.mjs';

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

test('PointRegion stores a separate object, signed leaf and zone number',()=>{
  const names=['None','Zone','iLeaf','ZoneNumber'];
  const raw=Buffer.from([1,5,8,2,34,255,255,255,255,3,1,2,0]);
  const parse=data=>pointRegion(data,names,ref=>'actor'+ref);
  assert.deepEqual(parse(raw),{object:'actor8',leaf:-1,zone:2});
  assert.throws(()=>parse(raw.subarray(0,7)));
  assert.throws(()=>parse(Buffer.concat([raw,Buffer.from([0])])),/end/);
  raw[4]=1;
  assert.throws(()=>parse(raw),/iLeaf/);
});

test('an anchor can occupy just one of the zones spanned by the placed brush',()=>{
  const nodes=[{p:[1,0,0,0],pair:[2,3],links:[-1,-1],leaves:[0,1]}];
  const scale={scale:[1,1,1],shearRate:0};
  const b={ref:7,sourceProperties:{location:[2,0,0],prePivot:[1,0,0],mainScale:scale,postScale:scale},
    polygons:[{vertices:[[-2,0,0],[2,0,0],[0,1,0]]}]};
  assert.deepEqual(modelBounds(nodes,b),{ref:7,anchor:3,zones:[2,3],stable:[2,3],possible:[2,3]});
  b.sourceProperties.rotation=[1,0,0];
  assert.throws(()=>modelBounds(nodes,b),/transform/);
});

const haveMap=existsSync(clientFile("Maps/17_22.unr"));
const preview=[bspFixture('v217-trace'),bspFixture('v214-trace'),bspFixture('v214-run')]
  .map(d=>d+'/visual-preview').find(d=>existsSync(d+'/solid-owners.csv'));

test('three native sightlines terminate beyond the direct neighbors of the camera',
  {skip:!haveMap || !preview || !existsSync('assets/world/bsp/visual-preview/zones.bzp1')},()=>{
    const {routes,frames,triangles}=buildScene(preview);
    assert.equal(triangles,6706);
    assert.equal(frames.length,41);
    assert.deepEqual(routes.slice(0,3).map(r=>[r.zone,...r.portals,r.wall,...r.wallZones]),
      [[11,0,190,288,0,15],[8,1247,2023,2041,0,7],[13,588,1865,1884,0,10]]);
    for (const r of routes.slice(0,3)) {
      const filter=frames.find(f=>f.name===r.name+'-neighbors').values[8];
      assert.equal(filter,(1<<r.zone)|(1<<2));
      assert.ok(r.wallZones.every(z=>!(filter&(1<<z))));
    }
    const plane=routes.find(r=>r.name==='plane');
    assert.deepEqual([plane.zone,plane.leaf,plane.back.zone,plane.back.leaf],[2,768,11,269]);
    const near=routes.find(r=>r.name==='near');
    assert.deepEqual([near.zone,near.leaf],[2,63]);
    assert.deepEqual(routes.filter(r=>!r.solidCandidates).map(r=>r.name),['near']);
  });

test('pinned UNR effect records agree with T3D and retain conflicts with the zone table',
  {skip:!haveMap || !existsSync(bspFixture('v199/out/myLevel.t3d'))},()=>{
    const {counts,effects,models}=inspectBounds();
    assert.deepEqual(counts,{models:292,possibleMultiple:111,sampledMultiple:2,outsideAnchor:37});
    assert.deepEqual(models.filter(m=>m.stable.length>1).map(m=>[m.ref,...m.stable]),[[254,2,5],[159,2,13]]);
    assert.equal(effects.count,181);
    assert.equal(effects.mismatches.filter(a=>a.zone!==a.hit.zone).length,46);
    const groups=Object.values(effects.groups);
    assert.equal(groups.reduce((n,g)=>n+g.ties,0),0);
    assert.equal(groups.filter(g=>g.reference===7).reduce((n,g)=>n+g.count,0),29);
    assert.equal(effects.groups['Emitter/LevelInfo0/2//0'].count,12);
    assert.equal(effects.groups['Emitter/ZoneInfo1/2/2/0'].count,5);
  });
