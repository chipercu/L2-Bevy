import {test} from "node:test";
import assert from "node:assert/strict";
import {tmpdir} from "node:os";
import {join} from "node:path";
import {mkdtempSync,mkdirSync,rmSync,writeFileSync} from "node:fs";
import {lightStore} from "./light-store.mjs";
import {readLights,compileLights,lumens,range} from "../web/light-model.mjs";

function fixture(){
  const b=Buffer.alloc(64);
  b.write("L2E1");b.writeUInt32LE(2,4);
  b.writeFloatLE(40,20);b.writeFloatLE(50,24);
  b.set([88,180,1,14,80,1,0,0],28);
  b[58]=6;
  return b;
}
test("light edits preserve other sources and source metadata",()=>{
  const original=fixture();
  const bytes=compileLights(original,{0:{y:-30.75,hue:255,type:0,radius:20}});
  const [a,b]=readLights(bytes);
  assert.equal(a.y,-30.75);assert.equal(a.hue,255);assert.equal(a.type,0);
  assert.equal(a.zone,14);assert.equal(a.corona,true);assert.equal(b.type,6);
  assert.equal(range(a),5);assert.equal(lumens(a),9000);
  assert.equal(lumens(readLights(compileLights(original,{0:{brightness:88000/180}}))[0]),88000);
  assert.deepEqual(Buffer.from(bytes.slice(31)),original.slice(31));
  assert.deepEqual(original,fixture());
  for(const bad of [{2:{}},{"00":{}},{0:{zone:0}},{0:{radius:0}},{0:{x:Infinity}},
    {0:{type:6}},{0:{brightness:501}},{0:{hue:1.1}},{0:{saturation:"0"}},null,[]])
    assert.throws(()=>compileLights(original,bad));
  assert.throws(()=>readLights(original.slice(1)));
});
test("light drafts reject conflicts and reimports and can be reset",t=>{
  const root=mkdtempSync(join(tmpdir(),"l2-light-"));
  t.after(()=>rmSync(root,{recursive:true,force:true}));
  const folder=join(root,"assets/world/environment");
  mkdirSync(folder,{recursive:true});
  const base=join(folder,"lights.l2e");
  writeFileSync(base,fixture());
  const store=lightStore(root);
  const {revision}=store.load();
  const update=store.save({revision,changes:{0:{brightness:110}}});
  assert.throws(()=>store.save({revision,changes:{}}),{status:409});
  assert.throws(()=>store.save({...update,changes:{0:{x:null}}}),{status:400});
  assert.equal(readLights(lightStore(root).load().data)[0].brightness,110);
  store.save({...update,changes:{}});
  assert.deepEqual(Buffer.from(store.load().data),fixture());
  const next=fixture();next[28]++;
  writeFileSync(base,next);
  assert.throws(()=>store.load(),{status:409});
});

import {existsSync} from "node:fs";
import {bakeLights} from "./light-store.mjs";

test("publisher bakes only opaque walls and uses the edited lamp position",{
  skip:!existsSync(".local/editor-tools/asset-index.exe")
},()=>{
  const cells=Buffer.alloc(12+3*24+4+56);
  cells.write("BSPED277");cells.writeUInt32LE(3,8);
  [-3,-3,2, 3,-3,2, 0,3,2].forEach((v,i)=>cells.writeDoubleLE(v,12+i*8));
  const rec=cells.length-56;
  cells.writeUInt32LE(1,rec+12);
  cells.writeUInt32LE(1,rec+20);cells.writeUInt32LE(2,rec+24);
  const head=Buffer.alloc(16);head.write("L2BSP001");head.writeUInt32LE(cells.length,12);
  const scene=()=>Buffer.concat([head,cells]);
  const base=fixture();
  const lamp=(patch={})=>compileLights(base,{0:patch});
  const bake=patch=>bakeLights(process.cwd(),lamp(patch),scene());
  const distance=bytes=>bytes.readUInt16LE(base.length+2*((64+32)*192+64+32));
  const first=bake();
  assert.equal(first.toString("ascii",0,4),"L2E2");
  assert.equal(first.length,base.length+49152);
  assert.equal(distance(first),2000);
  assert.equal(distance(bake({z:1})),1000);
  assert.equal(bake({type:0}).length,base.length);
  assert.deepEqual(bake({radius:44,hue:50,brightness:80}).subarray(base.length),first.subarray(base.length));
  cells.writeUInt32LE(7,rec+12);
  assert.equal(distance(bake()),65535);
  assert.throws(()=>bakeLights(process.cwd(),lamp(),scene().subarray(0,16)));
});
