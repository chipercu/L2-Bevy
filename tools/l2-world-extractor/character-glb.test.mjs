import {test} from "node:test";
import assert from "node:assert/strict";
import {existsSync, readFileSync} from "node:fs";
import {Binary, fighterScale, inverseBind, mapping, orientation, worldPose} from "./character-glb.mjs";

test("master scale is in map units and independent of outfit bounds",()=>{
  const master={origin:[0,0,25.2],rotation:[0,49152,0],scale:[1.03,1.03,1.03]};
  assert.equal(fighterScale(master),1.03/100);
  assert.equal(fighterScale({...master,scale:[2,2,2]}),0.02);
  assert.throws(()=>fighterScale({...master,scale:[1,2,1]}),/scale/);
  assert.throws(()=>fighterScale({...master,rotation:[0,0,0]}),/basis/);
});

test("inverse bind takes a child origin back to zero after a rotated parent",()=>{
  const q=Math.SQRT1_2;
  const joints=worldPose([
    {rotation:[0,0,q,q],translation:[3,4,0]},
    {rotation:[0,0,0,1],translation:[2,0,0]}
  ],[0,0]);
  const {translation:p}=joints[1];
  assert.ok(Math.abs(p[0]-3)<1e-6 && Math.abs(p[1]-6)<1e-6);
  const m=inverseBind(joints[1]);
  for(let i=0;i<3;i++)assert.ok(Math.abs(p[0]*m[i]+p[1]*m[i+4]+p[2]*m[i+8]+m[i+12])<1e-6);
  assert.equal(orientation([q,0,0,q],0)[0],-orientation([q,0,0,q],1)[0]);
});

test("reorder siblings only with matching reference, no generic substitution by index",()=>{
  const b=name=>({name,parent:0});
  const source=["root","left","right"].map(b), target=[source[0],source[2],source[1]];
  assert.deepEqual(mapping(source,target,target),[0,2,1]);
  assert.throws(()=>mapping(source,target,source),/hierarchy/);
  assert.throws(()=>mapping([...source.slice(0,2),b("other")],target,target),/unresolved/);
});

test("GLB accessors use aligned views and reject bad indices",()=>{
  const bin=new Binary();
  bin.accessor([1,0,2],"SCALAR",true);
  bin.accessor([[1,2,3]],"VEC3",false,true);
  assert.throws(()=>bin.accessor([65536],"SCALAR",true),/overflow/);
  assert.throws(()=>bin.accessor([[NaN,0,0]],"VEC3"),/accessor/);
  const bytes=bin.finish();
  assert.equal(bytes.readUInt32LE(8),bytes.length);
  assert.equal(bin.json.bufferViews[1].byteOffset,8);
  assert.deepEqual(bin.json.accessors[1].min,[1,2,3]);
});

const file="content/characters/MFighter.glb";
test("local GLB has seven skinned parts, embedded images and complete animation channels",
  {skip:!existsSync(file)},()=>{
    const bytes=readFileSync(file);
    const length=bytes.readUInt32LE(12);
    const d=JSON.parse(bytes.subarray(20,20+length));
    assert.equal(d.buffers[0].byteLength+length+28,bytes.length);
    assert.equal(d.skins[0].joints.length,70);
    assert.equal(d.meshes[0].primitives.length,7);
    const bounds=d.meshes[0].primitives.map(p=>d.accessors[p.attributes.POSITION]);
    assert.equal(Math.min(...bounds.map(a=>a.min[1])),0);
    assert.ok(Math.abs(Math.max(...bounds.map(a=>a.max[1]))-0.45913827)<1e-6);
    assert.ok(Math.abs(d.nodes[0].translation[1]-0.26)<0.002);
    assert.equal(d.images.length,7);
    for(const image of d.images){
      const offset=28+length+d.bufferViews[image.bufferView].byteOffset;
      assert.equal(bytes.toString("ascii",offset+1,offset+4),"PNG");
    }
    assert.equal(d.animations.length,5);
    for(const clip of d.animations){
      const targets=new Set();
      for(const {target,sampler} of clip.channels){
        targets.add(target.node+"/"+target.path);
        const {input,output}=clip.samplers[sampler];
        assert.equal(d.accessors[input].count,d.accessors[output].count);
        assert.ok(d.accessors[input].max[0]>0);
      }
      assert.equal(targets.size,140);
    }
  });
