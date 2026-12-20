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
import {stageTextures,activateTextures} from "./migrate-textures.mjs";
import {texture2D} from "./terrain-mips.mjs";
import {fillTextures,publishCollection} from "./asset-library.mjs";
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
  const stage=await stageTextures(root,1);
  assert.equal(syncTree(root).generation,before.generation);
  assert.throws(()=>activateTextures(root,"../out"));
  const backup=activateTextures(root,path.basename(stage));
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
  }
});
