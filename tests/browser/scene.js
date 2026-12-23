import {test,assert} from './harness.js';
import {compileScene,revision,visible,recordOffset,uvNeighbors} from "../../web/bsp-scene.mjs";
import {replay} from "../../web/bsp-selection.mjs";
const base=revision;
const sample={base,points:[[0,0,0],[2,0,0],[0,2,0]],faces:[{vertices:[0,1,2],kind:"solid"}]};

test("BSP editor and game retain unwrapped UVs at the original corners after a move",()=>{
  const face={...sample.faces[0],size:[128,256],origin:[-81984,147456,-128],axes:[[2,0,0],[0,0,-2]]};
  const mesh={...sample,faces:[face]};
  for(const game of [false,true]){
    const {bytes}=compileScene(mesh,{base,moves:[[0,3,2,0,1]]},{game});
    const view=new DataView(bytes.buffer);
    const coords=Array.from({length:6},(_,i)=>view.getFloat32(12+3*24+28+4*i,true));
    assert.deepEqual(coords,[1,-1,4.125,-1,1,-2.5625]);
  }
});

test("UV edits align the whole source face, preserve other corners and undo without drift",()=>{
  const face={kind:"solid",material:-8,size:[128,256],origin:[-81920,147456,0],axes:[[1,0,0],[0,0,1]]};
  const mesh={base,points:[[0,0,0],[1,0,0],[0,1,0],[1,1,0],[2,0,0]],
    polygons:new Map([["1/4",[0,1]],["2/4",[2]]]),
    faces:[{...face,key:"1/4",vertices:[0,1,2]},{...face,key:"1/4",vertices:[1,3,2]},
      {...face,key:"2/4",vertices:[1,4,3],origin:[-81960,147456,265]}]};
  const match=uvNeighbors(mesh,mesh.faces[0],new Map());
  assert.deepEqual(match,[{key:"2/4",offset:[40,-9]}]);
  assert.deepEqual(uvNeighbors(mesh,mesh.faces[0],new Map([["2/4",[1,2]]]))[0].offset,[41,-7]);
  assert.deepEqual(uvNeighbors(mesh,mesh.faces[0],new Map(),{"b:1/4":{ref:1}}),[]);
  const moves=[["uv","1/4",...match[0].offset]];
  for(const game of [false,true]){
    const bake=moves=>compileScene(mesh,{base,moves},{game});
    const original=bake([]),aligned=bake(moves);
    const start=recordOffset(original.bytes),before=new DataView(original.bytes.buffer),after=new DataView(aligned.bytes.buffer);
    assert.deepEqual(original.header,aligned.header);
    assert.deepEqual(original.bytes.slice(start+112),aligned.bytes.slice(start+112));
    for(const at of [start,start+56])for(let i=0;i<3;i++)for(const k of [0,1]){
      const pos=at+28+i*8+k*4;
      assert.equal(after.getFloat32(pos,true)-before.getFloat32(pos,true),match[0].offset[k]/face.size[k]);
    }
    assert.deepEqual(bake([...moves,["uv","1/4",0,0]]).bytes,original.bytes);
    assert.deepEqual(bake([]).bytes,original.bytes);
    assert.deepEqual(bake([...moves,[0,3,1,0,0]]).points,bake([[0,3,1,0,0]]).points);
  }
  mesh.faces[2].axes=[[0,1,0],[0,0,1]];
  assert.deepEqual(uvNeighbors(mesh,mesh.faces[0],new Map()),[]);
  for(const row of [["uv","9/0",0,1],["uv","1/4",NaN,0],["uv","1/4",0,16385],["uv","1/4",1,0,0]])
    assert.throws(()=>compileScene(mesh,{base,moves:[row]}));
});

test("compiled material table is shared across faces and preserves raw UVs",()=>{
  const program={kind:"wavePreview",motion:[0.1,0.1,0.1,0.1,0.05,0.05],tint:[0.35,0.85,1,150/255]};
  const face={...sample.faces[0],program,material:-316,kind:"water",size:[128,256],
    origin:[-81984,147456,-128],axes:[[2,0,0],[0,0,-2]]};
  const bake=(other,game)=>compileScene({...sample,faces:[face,{...face,program:other}]},{base,moves:[]},{game});
  for(const game of [true,false]){
    const {bytes}=bake(program,game);
    const offset=recordOffset(bytes);
    assert.equal(offset,12+3*24+52);
    const v=new DataView(bytes.buffer);
    assert.equal(v.getInt32(offset-48,true),-316);
    assert.equal(v.getFloat32(offset-24,true),Math.fround(0.1));
    assert.equal(v.getFloat32(offset+28,true),1);
    assert.throws(()=>recordOffset(bytes.slice(0,offset-1)));
  }
  assert.throws(()=>bake({...program,motion:[0,0,0,0,0,NaN]},false));
  assert.throws(()=>bake({...program,tint:[0,0,0,0]},true),/Конфликт/);
});

test("local BSP material changes only the render key and retains source UVs",()=>{
  const face={...sample.faces[0],key:"352/4",material:-77,size:[128,256],origin:[-81984,147456,-128],axes:[[2,0,0],[0,0,-2]]};
  const mesh={...sample,faces:[face]};
  const bindings={"b:352/4":{ref:0x10000001,size:512,alpha:true}};
  const {bytes}=compileScene(mesh,{base,moves:[]},{bindings});
  const start=recordOffset(bytes),v=new DataView(bytes.buffer);
  assert.equal(v.getInt32(start+4,true),-77);
  assert.equal(v.getUint32(start+12,true),0x10000001);
  assert.equal(v.getFloat32(start+28,true),1);
  assert.equal(mesh.faces[0].material,-77);
});

test("pivot rotation, scale, old translation, undo and invalid edits",()=>{
  const turn=[0,[0,1,2],0,0,90,"rotate"];
  const scale=[0,[0,1,2],2,1,1,"scale"];
  const points=replay(sample,[turn,scale,[0,3,0,0,10]]);
  assert.deepEqual(points.map(p=>p.map(x=>Math.round(x*100))),[[300,0,1],[300,200,1],[-100,0,1]]);
  assert.deepEqual(replay(sample,[]),sample.points);
  for(const row of [[0,[2],0,-3000,0],[0,[],1,2,3],[0,[1,1],1,2,3],[1,0,1,1,1],
      [0,3,1,0,1,"scale"],[0,3,361,0,0,"rotate"],[0,3,1,1,1,"other"]])
    assert.throws(()=>replay(sample,[row]));
  assert.throws(()=>compileScene(sample,{base:"other",moves:[]}));
});

test("hidden and isolated faces are independent of game service filtering",()=>{
  const game={game:true,hidden:new Set([1])};
  for(const kind of ["water","sheet","solid","sky"])assert(visible({kind},1,game));
  for(const kind of ["anti","portal","waterAnti"])assert(!visible({kind},1,game));
  assert(!visible({kind:"sheet"},1,{only:new Set([2])}));
  assert(!visible({kind:"sheet"},1,{disabled:new Set(["sheet"])}));
  assert.equal(compileScene(sample,{base,moves:[]},{hidden:new Set([0])}).shown,0);
});
