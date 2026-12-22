import test from "node:test";
import assert from "node:assert/strict";
import {terrainProfile,tileFrames,terrainFiles,palette,descriptor} from "./terrain-world.mjs";
import {terrainSlots,validTerrainKey,uniquePaths} from "./world-content.mjs";
import {animationArray,texture2D} from "./texture-levels.mjs";

test("world matching preserves groups, rejects duplicate paths and limits terrain targets",()=>{
  const item={path:"City.Group.Stone",kind:"texture"};
  const names=uniquePaths([item,{...item,path:"city.group.stone"},{...item,path:"City.Stone"}]);
  assert.equal(names.get("city.group.stone"),null);
  assert.equal(names.get("city.stone").path,"City.Stone");
  assert(!names.has("stone"));
  assert.equal(terrainSlots.length,14);
  for(const k of ["t:17_22:8","t:17_23:6","t:17_22:-1","t:17_22:01"])assert(!validTerrainKey(k));
});
test("terrain animation slices, metadata and limits",()=>{
  const maps=[35,78].map(n=>[{w:8,h:8,pixels:Buffer.alloc(8*8*4,n)}]);
  const ktx=animationArray(maps);
  const layers=tileFrames(ktx,2);
  assert.deepEqual(layers.map(l=>l.at(-1)[0]),[35,78]);
  assert.throws(()=>tileFrames(ktx,1));
  assert.throws(()=>terrainProfile({normal:"map"}));
  assert.throws(()=>terrainProfile({layers:[-4,1,2,0]}));
  const fx=terrainProfile({animation:{count:2,loopStart:0,fps:12}});
  const desc=descriptor("17_22",[{u:[.25,0,0,1],v:[0,.5,0,-1],slice:2,fx}],4);
  assert.equal(desc.readFloatLE(40),12);
  assert.equal(desc.readFloatLE(48),2);
  assert.equal(desc.readFloatLE(36),-1);
});
test("overriding one occurrence does not repaint another region sharing its source",()=>{
  const names=new Map(terrainSlots.map(s=>[s.ref.toLowerCase(),{surface:{levels:1}}]));
  const world={names,image:()=>({levels:[{w:256,h:256,pixels:Buffer.alloc(256*256*4,18)}]})};
  const tile=texture2D([{w:512,h:512,pixels:Buffer.alloc(512*512*4,72)}]);
  const files=terrainFiles(world,{"t:17_22:0":{digest:"a"}},()=>tile);
  assert.equal(files.get(palette).readUInt32LE(32),10);
  const regions=[...files.values()];
  assert.equal(regions[0].toString("ascii",0,4),"L2T2");
  assert.equal(regions[1].toString("ascii",0,4),"L2T1");
  assert.notEqual(regions[0].readUInt32LE(20),regions[1].readUInt32LE(40));
});