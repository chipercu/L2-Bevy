import test from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import {createHash} from "node:crypto";
import {zstdCompressSync} from "node:zlib";
import {readLevels,storeLevels,levelFile,firstLevel,decodeLevels,storeInputImage,readInputImage} from "./texture-levels.mjs";
import {findEncoder,gpuVariants} from "./release-textures.mjs";
import {texturePath} from "../web/asset-manager.mjs";
function migration(root,...args){
  const exe=path.resolve(".local/editor-tools/asset-index.exe");
  return JSON.parse(execFileSync(exe,args,{cwd:root,env:{...process.env,PATH:""},windowsHide:true,stdio:"pipe"}));
}
const stageTextures=(root,n)=>migration(root,"--prepare-textures",String(n)).stage;
const activateTextures=(root,name)=>migration(root,"--activate-textures",name).backup;
import {texture2D} from "./texture-levels.mjs";
import {execFileSync} from "node:child_process";
async function fillTextures(root,client,revision){
  fs.mkdirSync(path.join(root,".local"),{recursive:true});
  fs.writeFileSync(path.join(root,".local/editor-settings.ini"),"[sources]\nroot="+root+"\n");
  const {revision:current,added}=JSON.parse(execFileSync(path.resolve(".local/editor-tools/asset-index.exe"),["--textures",revision],{cwd:root,windowsHide:true,stdio:"pipe",env:{...process.env,L2_EDITOR_IMPORT_ROOT:root,L2_IMPORT_JSON:"1"}}));
  return {current,added};
}
import {publishCollection} from "./content-tree.mjs";
import {syncTree,textureReader,texturePixels} from "./content-tree.mjs";
const sha=b=>createHash("sha256").update(b).digest("hex");
function temp(t){
  const root=fs.mkdtempSync(path.join(os.tmpdir(),"ktx-test-"));
  t.after(()=>fs.rmSync(root,{recursive:true,force:true}));
  return root;
}

test("authored levels remain exact, even with equal raw hashes and different shapes",t=>{
  const dir=temp(t),pixels=Buffer.concat([Buffer.alloc(128,71),Buffer.alloc(32,16)]);
  const s={width:8,height:4,levels:2,digest:sha(pixels)},other={...s,width:4,height:8};
  for(const image of [s,other]){
    storeLevels(dir,image,pixels);
    const bytes=fs.readFileSync(levelFile(dir,image));
    assert.equal(decodeLevels(bytes,image).length,4);
    assert.deepEqual(readLevels(dir,image),pixels);
    assert.deepEqual(firstLevel(dir,{...image,sha:sha(bytes)}),pixels.subarray(0,128));
    assert.throws(()=>decodeLevels(bytes,{...image,levels:5}));
    assert.throws(()=>decodeLevels(bytes,{...image,width:2049}));
    for(const index of [0,12,28,44,80,88,96,bytes.length-1]){
      const bad=Buffer.from(bytes);bad[index]^=127;
      assert.throws(()=>decodeLevels(bad,image));
    }
  }
  assert.equal(fs.readdirSync(dir).length,2);
});

test("graph source images preserve non-power-of-two dimensions without external RGBA",t=>{
  const dir=temp(t),packet=Buffer.alloc(8+3*7*4,192);
  packet.writeUInt32LE(3);packet.writeUInt32LE(7,4);
  const id=storeInputImage(dir,packet);
  assert.equal(id,sha(packet));
  assert.deepEqual(readInputImage(dir,id),packet);
  assert.deepEqual(fs.readdirSync(dir),[id+".input.ktx2"]);
});

test("offline migration verifies old files, retains history and keeps an independent backup",async t=>{
  const root=temp(t),dir=path.join(root,"content/.registry/textures");
  fs.mkdirSync(dir,{recursive:true});
  const pixels=Buffer.alloc(64,44),digest=sha(pixels);
  const surface={type:"texture",digest,width:4,height:4,levels:1};
  const asset={id:"2".repeat(16),kind:"texture",links:[],dependencies:[],path:"Town.Road",file:"Textures/Town.utx",surface};
  fs.writeFileSync(path.join(dir,digest+".rgba.zst"),zstdCompressSync(pixels));
  const bytes=texture2D([{w:4,h:4,pixels}]),id=sha(bytes);
  const out={sha256:id,bytes:bytes.length,file:"textures/"+id+".ktx2"};
  fs.mkdirSync(path.join(root,"assets/textures"),{recursive:true});
  fs.writeFileSync(path.join(root,"assets",out.file),bytes);
  const revision=publishCollection(root,"staticMesh",[asset],{},new Map([[asset.id,out]]));
  const before=syncTree(root);
  const editor=path.join(root,"content/.registry/material-editor");
  fs.mkdirSync(editor,{recursive:true});
  const input=Buffer.alloc(72,42);
  input.writeUInt32LE(4,0);input.writeUInt32LE(4,4);
  const key=sha(input);
  fs.writeFileSync(path.join(editor,key+".rgba"),input);
  const stage=await stageTextures(root,1);
  assert.equal(path.dirname(stage),path.join(root,"temp"));
  assert.equal(syncTree(root).generation,before.generation);
  assert.throws(()=>activateTextures(root,"../out"));
  const source=path.join(dir,digest+".rgba.zst");
  const previous=fs.readFileSync(source);
  fs.appendFileSync(source,"changed");
  assert.throws(()=>activateTextures(root,path.basename(stage)));
  fs.writeFileSync(source,previous);
  const staged=path.join(stage,"content/.registry/tree.json");
  const ready=fs.readFileSync(staged);
  fs.appendFileSync(staged," ");
  assert.throws(()=>activateTextures(root,path.basename(stage)));
  assert.equal(syncTree(root).generation,before.generation);
  fs.writeFileSync(staged,ready);
  const backup=activateTextures(root,path.basename(stage));
  assert(!fs.existsSync(stage));
  assert.deepEqual(readInputImage(editor,key),input);
  assert(fs.existsSync(path.join(editor,key+".input.ktx2")));
  assert(fs.existsSync(path.join(backup,".registry/material-editor",key+".rgba")));
  assert(fs.existsSync(path.join(backup,"migration.json")));
  assert(fs.existsSync(path.join(backup,".registry/textures",digest+".rgba.zst")));
  const tree=syncTree(root);
  assert.equal(tree.current,revision);
  assert.equal(tree.rows[0].ext,".ktx2");
  assert.deepEqual(textureReader(root,tree)(id),bytes);
  assert.deepEqual(readLevels(dir,surface),pixels);
  assert.throws(()=>activateTextures(root,path.basename(stage)));
});

test("GPU profiles prefer enabled formats and always retain a verified fallback",()=>{
  const file="textures/demo.ktx2",index=new Set([file,"desktop/bc/"+file,"mobile/astc/"+file,"mobile/etc2/"+file]);
  assert.equal(texturePath(index,file,7),"desktop/bc/"+file);
  assert.equal(texturePath(index,file,6),"mobile/astc/"+file);
  assert.equal(texturePath(index,file,4),"mobile/etc2/"+file);
  assert.equal(texturePath(index,file,0),file);
  assert.equal(texturePath(new Set([file]),file,7),file);
  assert.equal(texturePath(index,"world/static.l2s",7),"world/static.l2s");
});

test("G16 data maps retain low bits and supplied levels, preview is isolated",async t=>{
  const root=temp(t),dir=path.join(root,"content/.registry/textures");
  const raw=Buffer.from([1,0,255,0,2,128,255,255,7,9]);
  const surface={format:"G16",type:"texture",width:2,height:2,levels:2,digest:sha(raw)};
  storeLevels(dir,surface,raw);
  const file=levelFile(dir,surface),bytes=fs.readFileSync(file);
  assert.equal(bytes.readUInt32LE(12),70);
  assert.equal(bytes.readUInt32LE(40),2);
  assert.deepEqual(readLevels(dir,surface),raw);
  assert.throws(()=>decodeLevels(bytes,{...surface,format:"BGRA8"}));
  for(const offset of [16,40,128+20,128+30,128+40]){
    const bad=Buffer.from(bytes);bad[offset]^=1;
    assert.throws(()=>decodeLevels(bad,surface));
  }
  const a={id:"a".repeat(16),kind:"texture",path:"A.Height",file:"Textures/A.utx",dependencies:[],links:[],surface};
  const revision=publishCollection(root,"staticMesh",[a],{});
  const [row]=syncTree(root).rows;
  assert.equal(row.format,"G16");
  assert.deepEqual([...texturePixels(root,row)],[0,0,0,255,0,0,0,255,128,128,128,255,255,255,255,255]);
  assert.deepEqual(await fillTextures(root,null,revision),{current:revision,added:0});
  await assert.rejects(fillTextures(root,null,"b".repeat(64)));
});

test("wide images stay within the same pixel budget",t=>{
  const dir=temp(t),pixels=Buffer.alloc(4096*4,91);
  const s={width:4096,height:1,levels:1,digest:sha(pixels)};
  storeLevels(dir,s,pixels);
  assert.deepEqual(readLevels(dir,s),pixels);
  assert.throws(()=>levelFile(dir,{...s,height:2048}));
});

const encoder=findEncoder(process.cwd());
test("Khronos encodes real BC, ASTC and ETC2 blocks with complete mip chains",{skip:!encoder},t=>{
  const root=temp(t);
  for(const [usage,alpha,bc] of [["color",255,132],["color",93,146],["normal",255,141]]){
    const pixels=Buffer.alloc(8*8*4,alpha);
    const ktx=texture2D([{w:8,h:8,pixels}]);
    const run=()=>[...gpuVariants(root,encoder,"textures/t.ktx2",ktx,usage)];
    const files=run();
    assert.deepEqual(files.map(([,b])=>b.readUInt32LE(12)),[bc,158,152]);
    assert(files.every(([,b])=>b.readUInt32LE(40)===4&&b.readUInt32LE(44)===0));
    assert.deepEqual(run(),files);
    assert(!fs.existsSync(path.join(root,"target/editor-cache")));
  }
});

import {animationGraph} from "./texture-levels.mjs";

function resolveAnimations(assets,rows){
  // Preserve the editor's ICU ordering for numeric names in cyclic clips.
  const textures=assets.filter(a=>a.kind==="texture").map(({id,path,file,ref,packageHash,surface})=>
    ({id,path,file,ref,packageHash,surface:surface&&{width:surface.width,height:surface.height,format:surface.format}}));
  const ids=new Map(textures.map(a=>[a.file+"#"+a.ref,a.id]));
  const rated=r=>r.min!==undefined||r.max!==undefined;
  const order=rows.map((_,i)=>i).sort((i,j)=>{
    const a=rows[i],b=rows[j];
    return Number(rated(b))-Number(rated(a))||a.path.localeCompare(b.path,"en",{numeric:true})||
      String(ids.get(a.file+"#"+a.ref)).localeCompare(ids.get(b.file+"#"+b.ref));
  });
  return animationGraph(textures,rows,order);
}
function mergeAnimations(previous,imported){
  return animationGraph(previous,imported);
}


import {animationArray} from "./texture-levels.mjs";
import {importGraph} from "../web/material-import.mjs";
import {materialOp} from "./texture-levels.mjs";
function check(ok){if(!ok)throw Error("attribute bounds")}
function readSequence(bytes,names,resolve){
  const steps=materialOp("sequence",names,bytes.toString("hex"))
    .map(([ref,seconds,action])=>({targetId:resolve(ref),seconds,action}));
  if(steps.length&&steps.every(s=>s.targetId))return steps;
}

function payload(data,obj){
  check(Number.isSafeInteger(obj.offset)&&obj.offset>=0&&Number.isSafeInteger(obj.size)&&obj.size>=0&&obj.offset+obj.size<=data.length);
  return data.subarray(obj.offset,obj.offset+obj.size).toString("hex");
}
function readRamp(data,names,obj){
  if(obj?.classPath==="Engine.Palette")return materialOp("ramp",names,payload(data,obj))??undefined;
}
import {fresh,make,lower as previewGraph,frameAt,timeline} from "../web/material-model.mjs";
import {compileGraph} from "./material-store.mjs";
function lower(doc){
  let expected;
  try{expected=previewGraph(doc);}
  catch(error){assert.throws(()=>compileGraph(doc));throw error;}
  const native=compileGraph(doc);
  assert.deepEqual(native,JSON.parse(JSON.stringify(expected)));
  return native;
}
import {zstdDecompressSync} from "node:zlib";

test("persistent torch repeats past the last frame without closing other open chains",()=>{
  function openChain(pkg){
    const assets=Array.from({length:16},(_,i)=>({id:"f"+i,file:pkg+".utx",kind:"texture",ref:i+1,
      path:pkg+".Flameset.de_fire_"+String(i).padStart(4,"0"),surface:{width:64,height:128}}));
    const rows=assets.slice(0,-1).map((a,i)=>({...a,next:i+2,target:assets[i+1].path,max:30}));
    return resolveAnimations(assets,rows).clips[0];
  }
  const clip=openChain("FX_E_T");
  assert.equal(clip.loop,true);
  assert.equal(clip.frames.length,16);
  assert.equal(clip.source.at(-1).next,undefined);
  const playback={fps:clip.fps,count:16,loopStart:clip.loopStart};
  assert.deepEqual([15,16,17,160,161].map(t=>frameAt(playback,t/30)),[15,0,1,0,1]);
  assert.equal(openChain("Other").loop,false);
  const edited={...clip,edited:true,loop:false};
  assert.equal(mergeAnimations([edited],[clip])[0].loop,false);
});

test("AnimNext follows signed links, preserves entry timing and deduplicates rotations",()=>{
  const assets=["A.P3","A.P1","B.P2"].map((p,i)=>({
    id:"key"+i,file:p[0]+".utx",path:p,ref:i+1,kind:"texture",surface:{width:2,height:2}
  }));
  const rows=[{...assets[0],next:2,target:"A.P1"},
    {...assets[1],next:-1,target:"B.P2",min:20,max:20,prime:2},
    {...assets[2],next:-1,target:"A.P3"}];
  const {clips,issues}=resolveAnimations(assets,rows);
  assert.deepEqual(issues,[]);assert.equal(clips.length,1);
  const [clip]=clips;
  assert.deepEqual(clip.frames,["key1","key2","key0"]);
  assert.equal(clip.source[0].prime,2);
  assert.equal(clip.fps,20);assert.equal(clip.loop,true);
  assert.deepEqual(resolveAnimations(assets,rows.toReversed()).clips,clips);
  const edited={...clip,fps:5,edited:true};
  assert.deepEqual(mergeAnimations([edited],clips),[edited]);
  assert.throws(()=>mergeAnimations([edited],[]));
  const broken=resolveAnimations(assets,[{...rows[1],target:"Missing"}]);
  assert.equal(broken.clips.length,0);assert.equal(broken.issues[0].reason,"unresolved");
  const intro=resolveAnimations(assets,[rows[0],rows[1],{...rows[2],target:"A.P1"}]);
  assert.equal(intro.clips[0].loopStart,1);
});

test("single playback, intro and looping use the same timeline",()=>{
  const clip={fps:20,count:10,loopStart:0};
  assert.equal(frameAt(clip,0.499),9);
  assert.equal(frameAt(clip,0.5),0);
  assert.equal(frameAt({...clip,loopStart:1},0.5),1);
  assert.equal(frameAt({...clip,loopStart:-1},3),9);
  const doc=fresh(),node=make("animated",1,0,0);
  doc.nodes[0]=node;
  assert.throws(()=>lower(doc));
  node.frames=["a".repeat(64),"b".repeat(64)];
  assert.deepEqual(lower(doc).animation,{fps:10,count:2,loopStart:0});
  node.values[7]=3;assert.throws(()=>lower(doc));
});

test("array layers preserve authored mip bytes and GPU profiles",t=>{
  const root=temp(t);
  const frames=[12,47,255].map(value=>[{w:8,h:4,pixels:Buffer.alloc(128,value)},
    {w:4,h:2,pixels:Buffer.alloc(32,255-value)}]);
  const bytes=animationArray(frames);
  assert.equal(bytes.readUInt32LE(32),3);
  assert.equal(bytes.readUInt32LE(40),4);
  const offset=Number(bytes.readBigUInt64LE(104)),len=Number(bytes.readBigUInt64LE(112));
  assert.deepEqual(zstdDecompressSync(bytes.subarray(offset,offset+len)),Buffer.concat(frames.map(f=>f[1].pixels)));
  assert.throws(()=>animationArray([frames[0]]));
  assert.throws(()=>animationArray([frames[0],[{w:2,h:2,pixels:Buffer.alloc(16)}]]));
  if(encoder)for(const [,data] of gpuVariants(root,encoder,"textures/clip.ktx2",bytes)){
    assert.equal(data.readUInt32LE(32),3);assert.equal(data.readUInt32LE(40),4);
  }
});

test("sequence edits are atomic, enforce compatible frames and survive reload",async t=>{
  const {library}=await import("./material-store.mjs");
  const root=temp(t),dir=path.join(root,"content/.registry/textures");
  const assets=[1,2,3].map(i=>{
    const width=i===3?4:2,raw=Buffer.alloc(width*8,i);
    const surface={width,height:2,type:"texture",levels:1,digest:sha(raw)};
    storeLevels(dir,surface,raw);
    return {id:String(i).repeat(16),path:"Town.Flame"+i,kind:"texture",file:"Textures/Town.utx",dependencies:[],links:[],surface};
  });
  publishCollection(root,"staticMesh",assets,{});syncTree(root);
  const post=(route,body)=>postMaterial(root,route,body);
  const [first,next,wrong]=assets.map(a=>a.id);
  const clip={frames:[first,next],name:"Flame",fps:20,loop:true,loopStart:0};
  const saved=await post("animation",{id:null,revision:0,clip});
  assert.equal(saved.status,200,saved.error);
  const id=saved.clipId;
  const file=path.join(root,"content/Textures/Town/Flame.anim.json");
  assert.equal(JSON.parse(fs.readFileSync(file)).id,id);
  assert.equal((await post("animation",{revision:0,id,clip})).status,409);
  clip.frames=[first,wrong];
  assert.equal((await post("animation",{revision:1,id,clip})).status,422);
  clip.frames=[next,first];clip.fps=8;
  assert.equal((await post("animation",{revision:1,id,clip})).status,200);
  assert.deepEqual(library(root).animations[0].frames,[next,first]);
  const graph=await post("image",{animation:id});
  assert.equal(graph.frames.length,2);
  assert.equal(graph.fps,8);
  assert.equal(syncTree(root).rows.filter(r=>r.ext===".anim.json").length,1);
  fs.appendFileSync(file,"external change");
  assert.equal((await post("animation",{revision:2,id,clip:{...clip,fps:15}})).status,422);
  assert.equal(library(root).revision,2);
});

import {withMeshMaterials,meshSlots} from "./mesh-materials.mjs";
import {preparedPacket} from "../web/static-glb.mjs";
import {mappedSlots} from "../web/asset-compiler.mjs";

import {applyAttributes} from "./content-tree.mjs";

test("legacy billboard metadata is separate from vertex-only requests and requires a matching snapshot",t=>{
  const root=temp(t),dir=path.join(root,"content/.registry/attributes");
  fs.mkdirSync(dir,{recursive:true});
  const revision="a".repeat(64),id="f".repeat(16),meshes={[id]:"b".repeat(64)};
  fs.writeFileSync(path.join(dir,revision+".json"),JSON.stringify({schema:1,revision,meshes,cubes:{}}));
  const file=path.join(dir,revision+".billboards.json");
  fs.writeFileSync(file,JSON.stringify({schema:1,revision,ids:[id]}));
  const models=[{kind:"mesh",id},{kind:"mesh",id:"c".repeat(16)}];
  assert.deepEqual(applyAttributes(root,revision,[]),meshes);
  assert.deepEqual(applyAttributes(root,revision,models),meshes);
  assert.equal(models[0].billboard,true);
  assert.equal(models[1].billboard,undefined);
  assert.deepEqual(applyAttributes(root,revision,models),meshes);
  fs.writeFileSync(file,JSON.stringify({schema:1,revision:"d".repeat(64),ids:[id]}));
  assert.throws(()=>applyAttributes(root,revision,models));
});

test("mesh materials recover independent slots, reuse KTX2 and keep edits above automatic defaults",async t=>{
  const root=temp(t),tex="1".repeat(16),mat="2".repeat(16),id="3".repeat(16);
  const image=texture2D([{w:1,h:1,pixels:Buffer.from([23,45,67,255])}]),map=sha(image);
  const a={id:tex,kind:"texture",path:"T.Floor",dependencies:[],links:[],
    surface:{type:"texture",width:1,height:1,levels:1,digest:sha(Buffer.from([23,45,67,255]))}};
  const b={id:mat,kind:"material",path:"T.Scroll",classPath:"Engine.TexPanner",ref:11,packageHash:"c".repeat(64),
    ir:{op:"pan",status:"linked",tags:[{name:"PanDirection",value:[0,0,0]},{name:"PanRate",value:0.5}]},
    dependencies:[tex],links:[{property:"Material",targetId:tex,path:a.path}]};
  const mesh={id,kind:"mesh",path:"Town.Floor",dependencies:[tex,mat],
    links:[{slot:0,targetId:mat,path:b.path},{slot:1,status:"missing-package"},
      {slot:2,targetId:tex,path:a.path},{slot:3,targetId:tex,path:a.path}]};
  const bytes=Buffer.alloc(48+4*24+32*3+20);
  bytes.write("L2M1");bytes.writeBigUInt64LE(BigInt("0x"+id),4);
  bytes.writeUInt32LE(3,12);bytes.writeUInt32LE(9,16);bytes.writeUInt32LE(4,20);
  for(const {slot,targetId} of mesh.links){
    const at=48+24*slot;
    bytes.writeUInt32LE(slot,at);bytes.writeUInt32LE(3*slot,at+4);
    bytes.writeUInt32LE(slot===3?0:3,at+8);
    if(targetId){bytes.writeUInt32LE(1,at+12);bytes.writeBigUInt64LE(BigInt("0x"+targetId),at+16);}
  }
  assert.deepEqual(meshSlots(bytes,mesh),[0,1,2]);
  const invalid=Buffer.from(bytes);invalid[64]^=1;
  assert.throws(()=>meshSlots(invalid,mesh));
  const digest=sha(bytes),file="meshes/"+digest+".l2m";
  fs.mkdirSync(path.join(root,"assets/meshes"),{recursive:true});
  fs.writeFileSync(path.join(root,"assets",file),bytes);
  const revision=publishCollection(root,"staticMesh",[a,b,mesh],{models:[id]},new Map([
    [id,{file,sha256:digest,bytes:bytes.length}],[tex,{file:"textures/"+map+".ktx2",sha256:map,bytes:image.length}]
  ]));
  const load=async()=>withMeshMaterials(root,{revision,models:[{assetId:id,vertices:3,triangles:3,game:{digest,bytes:bytes.length}}],registry:{assets:[a,b,mesh]}});
  const scene=()=>withMeshMaterials(root,{revision,regions:[],models:[{assetId:id,vertices:3,triangles:3,game:{digest,bytes:bytes.length}}]});
  const [first,other,placed]=await Promise.all([load(),load(),scene()]);
  assert.deepEqual(placed.models,first.models);
  assert.deepEqual(placed.autoMaterials,first.autoMaterials);
  assert.deepEqual(await scene(),placed);
  const model=first.models[0];
  assert.equal(mappedSlots(model),2);
  assert.deepEqual(model.game.missing,[1]);
  assert.equal(first.autoMaterials.recovered,2);
  assert.equal(model.overrides[0].digest,map);
  assert.equal(model.overrides[0].profile[0],0.5);
  assert.deepEqual(first,other);
  other.models[0].game.missing.push(999);
  other.models[0].overrides[0].profile[0]=999;
  assert.deepEqual(await load(),first);
  const packet=await preparedPacket(Uint8Array.from(bytes).buffer,model,[0,0,0]);
  const tail=Buffer.from(packet.bytes).subarray(20+32*3+20);
  assert.equal(tail.toString("ascii",0,4),"SUR2");
  assert.equal(tail.readUInt32LE(4+188+8),65535);
  assert.equal(tail.subarray(4+2*188+12,4+2*188+44).toString("hex"),map);
  const dir=path.join(root,"content/.registry/material-editor");
  fs.mkdirSync(dir,{recursive:true});
  const target="m:"+id+":0",state={schema:1,revision:1,bindings:{},materials:[
    {id:mat,graph:{size:512},digest:"a".repeat(64),source:{id:mat,hash:b.packageHash,ref:b.ref}},
    {id:"user",graph:{size:256},digest:"b".repeat(64)}]};
  const current=async()=>{
    fs.writeFileSync(path.join(dir,"library.json"),JSON.stringify(state));
    return (await load()).models[0].overrides[0].digest;
  };
  assert.equal(await current(),"a".repeat(64));
  state.bindings[target]="user";
  assert.equal(await current(),"b".repeat(64));
  state.bindings={};state.materials=[];
  assert.equal(await current(),map);
  const stream=Buffer.alloc(24);stream.writeFloatLE(0.75);
  const multiple=Buffer.concat([bytes,Buffer.alloc(24),stream]);
  const dual={...model,uvSets:3,game:{...model.game,digest:sha(multiple),bytes:multiple.length},
    overrides:{0:{...model.overrides[0],secondaryUV:2,layers:[-8,1,2,0]}}};
  const build=m=>preparedPacket(Uint8Array.from(multiple).buffer,m,[0,0,0]);
  const extra=Buffer.from((await build(dual)).bytes).subarray(20+32*3+20);
  assert.equal(extra.toString("ascii",0,4),"UV01");
  assert.deepEqual([...extra.subarray(4,9)],[3,0,8,0,0]);
  assert.equal(extra.readFloatLE(9),0.75);
  assert.equal(extra.toString("ascii",33,37),"SUR3");
  const triple={...dual,overrides:{0:{...dual.overrides[0],uvChannel:2,secondaryUV:0,maskUV:1,layers:[-9,0,3,2]}}};
  const uv3=Buffer.from((await build(triple)).bytes).subarray(20+32*3+20);
  assert.equal(uv3[6],18);
  assert.equal(uv3.readFloatLE(33),0.75);
  assert.equal(uv3.toString("ascii",57,61),"SUR3");
  await assert.rejects(build({...dual,overrides:{0:{...dual.overrides[0],secondaryUV:3}}}),/UV3/);
  // A source edit below the slot must invalidate its parent and the generated map.
  const parent={...b,id:"4".repeat(16),path:"T.Parent",ref:12,dependencies:[mat],
    links:[{property:"Material",targetId:mat,path:b.path}]};
  const nestedMesh=structuredClone(mesh);
  nestedMesh.dependencies=[tex,parent.id];
  nestedMesh.links[0]={slot:0,targetId:parent.id,path:parent.path};
  const data=Buffer.from(bytes);
  data.writeBigUInt64LE(BigInt("0x"+parent.id),64);
  const hash=sha(data),name="meshes/"+hash+".l2m";
  fs.writeFileSync(path.join(root,"assets",name),data);
  const rev=publishCollection(root,"staticMesh",[a,b,parent,nestedMesh],{models:[id]},new Map([
    [id,{file:name,sha256:hash,bytes:data.length}],[tex,{file:"textures/"+map+".ktx2",sha256:map,bytes:image.length}]
  ]));
  const edited=fresh("Child");
  state.materials=[{id:mat,graph:edited,digest:"c".repeat(64),source:{id:mat,hash:b.packageHash,ref:b.ref}}];
  const nested=async()=>{
    fs.writeFileSync(path.join(dir,"library.json"),JSON.stringify(state));
    const result=await withMeshMaterials(root,{revision:rev,models:[{assetId:id,game:{digest:hash}}]});
    assert.equal(result.nestedIssues,undefined,JSON.stringify(result.nestedIssues));
    return result.models[0].overrides[0].digest;
  };
  const original=await nested();
  assert.notEqual(original,map);
  const generated=path.join(root,"assets/textures",original+".ktx2");
  fs.unlinkSync(generated);
  assert.equal(await nested(),original);
  assert.equal(sha(fs.readFileSync(generated)),original);
  edited.nodes[0].values[0]="#44cc11";
  assert.notEqual(await nested(),original);
});

test("source UV channels survive alias removal and use separate samples for masked layers",()=>{
  const graph=fresh();
  const tex=make("texture",1,0,0);tex.image="a".repeat(64);
  const coord=make("coordinates",2,0,0,[1]);coord.values=[2];
  const mix=make("combine",3,0,0,[1,2,2]);mix.values=[5,3,1,1];
  graph.nodes=[tex,coord,mix,make("output",4,0,0,[3])];
  const plan=lower(graph);
  assert.equal(plan.secondaryUV,2);assert.deepEqual(plan.layers,[-9,1,3,1]);
  assert.equal(plan.extra[1].at(-1).inputs[1],null);
  const mask=make("coordinates",5,0,0,[1]);mask.values=[1];
  graph.nodes.push(mask);mix.inputs=[2,1,5];
  const triple=lower(graph);
  assert.deepEqual([triple.uvChannel,triple.secondaryUV,triple.maskUV],[2,0,1]);
  assert.deepEqual(triple.layers,[-9,1,3,2]);
  graph.nodes.pop();
  mix.values=[2,3,2,0];mix.inputs=[2,1,null];
  assert.deepEqual(lower(graph).layers,[-8,2,2,0]);
  assert.equal(lower(graph).secondaryUV,0);
  graph.nodes.at(-1).inputs=[2,null];
  assert.equal(lower(graph).uvChannel,2);
});

test("sequence timing preserves hold, fade, end pose and zero-time events",()=>{
  const seq=make("sequence",3,0,0,[1,2]);
  seq.values=[0,1,0,1,1,0,0,0,0];
  assert.equal(timeline(seq,7).values[0],1);
  assert.ok(Math.abs(timeline(seq,21).values[0]-0.4)<1e-6);
  assert.deepEqual(timeline(seq,30).inputs,[2,2,null]);
  assert.deepEqual(timeline(seq).clip,{count:31,fps:15,loopStart:-1});
  seq.values.fill(0);assert.throws(()=>timeline(seq),/событие/);
  const names=["None","Material","Time","Action"];
  const data=Buffer.from("0201050102240000803f0301000001050202240000004003010100","hex");
  assert.deepEqual(readSequence(data,names,n=>"id"+n),[
    {targetId:"id1",seconds:1,action:0},{targetId:"id2",seconds:2,action:1}]);
  assert.equal(readSequence(data,names,()=>undefined),undefined);
  assert.throws(()=>readSequence(data.subarray(0,-2),names,n=>n));
});

test("a versioned child edit is inlined once and retains the parent's blend mode",async()=>{
  const a={id:"a",kind:"material",path:"P.Red",links:[],packageHash:"1".repeat(64),ref:1,
    ir:{op:"constant",tags:[{name:"Color",value:[0,0,255,128]}]}};
  const parent={id:"b",path:"P.Parent",kind:"material",links:[{property:"Material",targetId:"a"}],
    ir:{op:"blend",tags:[{name:"FrameBufferBlending",value:2}]}};
  const entry={source:{id:a.id,hash:a.packageHash,ref:1},graph:fresh()};
  const before=JSON.stringify(entry),edits=new Map([["a",entry]]);
  const open=()=>importGraph(parent,new Map([["a",a]]),null,null,edits);
  const graph=await open();
  assert.equal(JSON.stringify(entry),before);
  assert.deepEqual(graph.applied,["a"]);
  assert.equal(lower(graph).profile[26],2);
  assert.equal(graph.nodes[0].values[0],"#38cbb0");
  entry.source.ref++;
  assert.deepEqual((await open()).nodes[0].values,["#ff0000",128/255]);
});


import {sampleUV} from "../web/material-model.mjs";
import {encodeMap} from "./material-store.mjs";


test("masked FadeColor, independent reflection, vertex opacity and gain",()=>{
  const doc=fresh(),nodes=doc.nodes;
  const append=(type,inputs,values)=>{
    const n=make(type,nodes.length+1,0,0,inputs);
    if(values)n.values=values;
    nodes.push(n);return n.id;
  };
  const b=append("fadeLinear",[1]),tex=append("texture",[]);
  nodes.at(-1).image="f".repeat(64);
  const combo=append("combine",[tex,b,tex],[5,3,1,1]);
  const env=append("environment",[tex]),reflect=append("specular",[combo,env,1],[2]);
  nodes[1].inputs=[reflect,null];
  const plan=lower(doc);
  assert.deepEqual(plan.layers,[-14,1,5,2]);
  assert.equal(plan.extra.length,4);
  assert.equal(plan.profile[15],-0.5);
  const vertex=append("vertex",[]),alpha=append("channel",[vertex],[3]);
  nodes[1].inputs=[tex,alpha];
  assert.deepEqual(lower(doc).layers,[-15,0,1,0]);
  const second=append("coordinates",[tex],[1]);
  nodes[1].inputs=[append("combine",[tex,tex,second],[5,3,2,1]),null];
  const masked=lower(doc);
  assert.deepEqual(masked.layers,[-9,9,3,2]);
  assert.deepEqual([masked.secondaryUV,masked.maskUV],[0,1]);
  const multi=append("combine",[tex,second,null],[2,3,2,0]);
  nodes[1].inputs=[append("specular",[multi,env,1]),null];
  assert.deepEqual(lower(doc).layers,[-18,2,4,1]);
});

test("a texture shared by distinct UV branches retains its original sample",()=>{
  const doc=fresh(),tex=make("texture",1,0,0);
  tex.image="2".repeat(64);
  const scale=make("scale",2,0,0,[1]);scale.values=[2,3,0,0];
  const pan=make("pan",3,0,0,[2]);pan.values=[0.25,0];
  doc.nodes=[tex,scale,pan,make("multiply",4,0,0,[1,3]),make("output",5,0,0,[4])];
  const plan=lower(doc);
  assert.equal(plan.animation.count/plan.animation.fps,4);
  assert.deepEqual(plan.color.map(n=>n.type),["texture","sampleUV","multiply","output"]);
  assert.deepEqual(sampleUV(plan.color[1],1).values,[2,3,0.5,0,0]);
  assert.deepEqual(tex.values,[1,1,0,0,0]);
  pan.values=[0.25,Math.SQRT2];
  assert.throws(()=>lower(doc),/периода/);
});

test("source palette, generated frame and static reflection share a bounded array",()=>{
  const ramp=Buffer.alloc(1024,211);
  const raw=Buffer.concat([Buffer.from([0,64,4]),ramp]);
  const obj={offset:0,size:raw.length,classPath:"Engine.Palette"};
  assert.equal(readRamp(raw,["None"],obj),ramp.toString("hex"));
  assert.equal(readRamp(raw,["None"],{...obj,size:raw.length-1}),undefined);
  const doc=fresh(),fire=make("fire",3,0,0);
  fire.ramp=ramp.toString("hex");
  doc.nodes.push(fire,make("environment",4,0,0,[1]),make("specular",5,0,0,[3,4,1]));
  doc.nodes[1].inputs=[5,null];
  const plan=lower(doc);
  assert.deepEqual(plan.layers,[-23,16,18,1]);
  assert.equal(plan.extra.length,17);
  assert.equal(encodeMap(plan.extra[7],128,0)[12],11);
  assert.equal(encodeMap(plan.extra[7],128,0).readFloatLE(16),0.5);
  assert.equal(plan.extra[15][0].type,"color");
  fire.ramp="00";assert.throws(()=>lower(doc),/палитра/);
});

test("selecting an event or user texture only compiles the selected branch",async()=>{
  for(const type of ["step","userTexture","trigger"]){
    const doc=fresh(),choice=make(type,4,0,0,[1,3]);
    doc.nodes.push(make("color",3,0,0),choice);
    doc.nodes[1].inputs=[4,null];
    assert.equal(lower(doc).color[0].id,1);
    choice.values=[1];assert.equal(lower(doc).color[0].id,3);
    if(type!=="trigger"){choice.values=[2];assert.throws(()=>lower(doc),/подключите/);}
  }
  const root={id:"m",classPath:"Engine.TexEnvMap",path:"M.NoImage",kind:"material",links:[],ir:{status:"unsupported",tags:[]}};
  await assert.rejects(importGraph(root,new Map()),/текстуру/);
  const doc=await importGraph(root,new Map(),null,null,null,{repair:true});
  assert.throws(()=>lower(doc),/подключите/);
  doc.nodes.push(make("color",3,0,0));doc.nodes[0].inputs=[3];
  assert.equal(lower(doc).profile[3],1);
});

test("independent oscillation axes use the same bounds as the packet reader",()=>{
  const doc=fresh(),wave=make("wave",3,0,0,[1]);
  doc.nodes.push(wave);doc.nodes[1].inputs=[3,null];
  wave.values=[1,3,0.2,1,0.3,0.2,0,0.5,0.75,0.25];
  const plan=lower(doc);
  assert.deepEqual(plan.layers,[-12,13,1,0]);
  assert.deepEqual(plan.profile.slice(0,2),[0.75,0.25]);
  assert.deepEqual(plan.profile.slice(8,12),[0.2,1,0.3,0.2]);
  wave.values[1]=4;assert.throws(()=>lower(doc));
  doc.nodes[2]=make("spin",3,0,0,[1]);doc.nodes[2].values[0]=2;
  assert.deepEqual(lower(doc).layers,[-13,2,1,0]);
});

test("a triggered wave follows the existing AnimNext clock and loop start",()=>{
  const doc=fresh(),clip=make("animated",1,0,0);
  clip.frames=["a".repeat(64),"b".repeat(64)];clip.values[7]=2;
  const wave=make("wave",2,0,0,[1]),pick=make("trigger",3,0,0,[1,2]);
  doc.nodes=[clip,wave,pick,make("output",4,0,0,[3])];
  const idle=lower(doc);pick.values[0]=1;
  const active=lower(doc);
  assert.deepEqual(active.animation,idle.animation);
  assert.equal(active.layers,undefined);
  assert.notDeepEqual(active.color[0].uvFrames[0],active.color[0].uvFrames[1]);
  assert.equal(encodeMap(active.color,128,1,id=>{
    assert.equal(id,clip.frames[1]);return Buffer.alloc(12);
  })[12],1);
});

test("unknown Combiner operations require an explicit choice before saving",async()=>{
  const n={id:"m",kind:"material",classPath:"Engine.Combiner",path:"Broken.C",
    ir:{op:"combine",status:"linked",tags:[]},links:["Material1","Material2"].map(property=>({property,targetId:"x"}))};
  const registry=new Map([["x",{id:"x",kind:"texture",path:"Base",links:[]}]]);
  const image=async()=>({image:"a".repeat(64)});
  await assert.rejects(importGraph(n,registry,image),/операция/);
  const doc=await importGraph(n,registry,image,null,null,{repair:true});
  assert.throws(()=>lower(doc),/Выберите операции/);
  doc.nodes.find(n=>n.type==="combine").values[0]=2;
  assert.equal(lower(doc).color.at(-2).type,"combine");
});

test("material saves, assignments and failed edits survive a fresh library read",async t=>{
  const {library,assignments}=await import("./material-store.mjs");
  const root=temp(t);
  const post=(route,body)=>postMaterial(root,route,body);
  const graph=fresh("Brick"),target="m:"+"a".repeat(16)+":1023";
  const saved=await post("save",{revision:0,id:null,graph});
  assert.equal(saved.status,200,saved.error);
  const id=saved.selected;
  const original=library(root);
  assert.equal(original.materials[0].graph.name,graph.name);
  assert.equal((await post("save",{revision:1,id:null,graph:fresh("brick")})).status,422);
  assert.equal((await post("assign",{revision:1,id,target:target+"0"})).status,422);
  assert.deepEqual(library(root),original);
  assert.equal((await post("assign",{revision:1,id,target})).status,200);
  assert.equal(assignments(library(root))[target].id,id);
  assert.equal((await post("assign",{revision:1,id:null,target})).status,409);
  assert.equal((await post("assign",{revision:2,id:null,target})).status,200);
  const stale=await post("save",{revision:2,id,graph:fresh("Stale")});
  assert.equal(stale.status,409);
  assert.equal(library(root).materials[0].graph.name,"Brick");
  assert.deepEqual(library(root).bindings,{});
});

test("native source graph preserves slot order, masks and repeated inputs",async()=>{
  const {sourceGraph}=await import("./mesh-materials.mjs");
  const tex={id:"t",kind:"texture",path:"A.T",classPath:"Engine.Texture",links:[],surface:{width:64,height:64}};
  const shader={id:"s",kind:"material",path:"A.S",classPath:"Engine.Shader",links:[
    {property:"Diffuse",targetId:"t"},{property:"Opacity",targetId:"t"}],
    ir:{op:"shader",status:"linked",tags:[{name:"AlphaTest",value:true},{name:"AlphaRef",value:64}]}};
  const byId=new Map([[tex.id,tex],[shader.id,shader]]);
  const image="1".repeat(64),files=new Map([["t",{sha256:image}]]);
  const graph=await importGraph(shader,byId,async()=>({image}));
  const native=sourceGraph(shader,byId,files,new Map(),null,new Map());
  const normalize=v=>JSON.parse(JSON.stringify(v,(key,value)=>["x","y"].includes(key)?undefined:value));
  assert.deepEqual(normalize(native.compiled),normalize(previewGraph(graph)));
  assert.deepEqual(native.graph.notes,graph.notes);
  shader.links[0].targetId="s";
  assert.throws(()=>sourceGraph(shader,byId,files,new Map(),null,new Map()),/цикл/);
});
import {materialFile as invokeMaterial} from "./content-tree.mjs";
import {randomUUID} from "node:crypto";
function postMaterial(root,route,body){
  try{
    const command="editor-"+(route==="image"?"asset":route);
    const result=JSON.parse(invokeMaterial(root,command,JSON.stringify(body),randomUUID()));
    return {status:200,...result};
  }catch(e){
    return {status:e.message.includes("Библиотека изменилась")?409:422,error:e.message};
  }
}

test("material commands work without Node on the editor PATH",async t=>{
  const restart=(await import("./editor-fixture.mjs")).editorFixture(t,{PATH:process.env.SystemRoot+"\\System32"});
  const root=temp(t);
  fs.mkdirSync(path.join(root,".local/editor-tools"),{recursive:true});
  fs.copyFileSync(".local/editor-tools/asset-index.exe",path.join(root,".local/editor-tools/asset-index.exe"));
  const origin=await restart(root);
  const base=origin+"/asset-compiler/";
  const {token}=await (await fetch(base+"status")).json();
  const post=(op,data)=>fetch(base+"materials/"+op,{method:"POST",headers:{origin,"x-l2-token":token,"content-type":"application/json"},body:JSON.stringify(data)});
  const graph=fresh("Native");
  const preview=await post("preview",{graph});
  assert.equal(preview.status,200);
  assert.equal((await preview.arrayBuffer()).byteLength,128*128*4);
  const draft=await (await post("draft",{graph})).json();
  assert.equal(draft.size,128);
  assert.equal((await fetch(origin+"/assets/textures/"+draft.digest+".ktx2")).status,200);
  const saved=await post("save",{graph,id:null,revision:0});
  const state=await saved.json();
  assert.equal(saved.status,200,state.error);
  assert.equal(state.revision,1);
  assert.equal((await post("assign",{id:state.selected,target:"m:aaaaaaaaaaaaaaaa:0",revision:1})).status,200);
  assert.equal((await post("save",{id:state.selected,revision:1,graph})).status,409);
  assert.equal((await fetch(base+"catalog.json")).status,200);
  const invalid=structuredClone(graph);
  invalid.nodes[1].inputs[0]=invalid.nodes[1].id;
  assert.equal((await post("preview",{graph:invalid})).status,422);
});
test("native node constraints track the browser schema",async()=>{
  const {types}=await import("../web/material-model.mjs");
  const schema=Object.fromEntries(Object.entries(types).map(([kind,t])=>[kind,[t.ports.length,...t.params.map(([,v,l,h,c])=>typeof v==="string"?"color":[l,h,!!c])]]));
  assert.deepEqual(schema,JSON.parse(fs.readFileSync("crates/l2-materials/src/editor/nodes.json")));
});
