import test from 'node:test';
import assert from 'node:assert/strict';
import { diffuseChain, maskChain, texture2D } from './texture-levels.mjs';

const pixels = Buffer.from([0,0,0,0, 255,255,255,255, 0,0,0,0, 255,255,255,255]);
const level = {w:2,h:2,pixels};
test('smaller AlphaMap uses clamped texel centers and linear coverage mips', () => {
  const chain=maskChain([[level]],4);
  assert.deepEqual([...chain[0].subarray(0,16)].filter((_,i)=>i%4===0), [0,64,191,255]);
  assert.deepEqual([...chain[2]],[128,0,0,0]);
});
test('authored mip takes precedence and preview fallback averages RGB in linear light', () => {
  assert.deepEqual([...diffuseChain([level])[1]],[188,188,188,128]);
  const authored={w:1,h:1,pixels:Buffer.from([1,2,3,4])};
  assert.equal(diffuseChain([level,authored])[1],authored.pixels);
  assert.deepEqual([...maskChain([[level,authored]],2)[1]],[4,0,0,0]);
});

test('BSP KTX2 preserves a rectangular 2D texture down to a single texel',()=>{
  for(const [w,h] of [[4,2],[2,4]]){
    const input={w,h,pixels:Buffer.alloc(32,127)};
    const file=texture2D([input]);
    assert.deepEqual([20,24,32,40].map(i=>file.readUInt32LE(i)),[w,h,0,3]);
    assert.deepEqual([0,1,2].map(i=>Number(file.readBigUInt64LE(96+24*i))),[32,8,4]);
    assert.deepEqual([...diffuseChain([input]).at(-1)],[127,127,127,127]);
  }
});

test("native texture profiles retain reference byte stream from e93f423",async()=>{
  const {createHash}=await import("node:crypto");
  const {textureG16,animationArray,textureSource}=await import("./texture-levels.mjs");
  const hash=createHash("sha256");
  function sample(w,h,stride=4){
    const pixels=Buffer.alloc(w*h*stride);
    for(let i=0;i<pixels.length;i++)pixels[i]=(i*i+17*i+13)&255;
    return {w,h,pixels};
  }
  for(const [w,h] of [[1,1],[2,4],[256,128],[128,256],[512,512]]){
    const levels=[sample(w,h)];
    hash.update(texture2D(levels));
    hash.update(textureG16([sample(w,h,2)]));
    hash.update(animationArray([levels,levels]));
    for(const mip of diffuseChain(levels))hash.update(mip);
  }
  hash.update(textureSource(3,5,sample(3,5).pixels));
  for(const mip of maskChain([[sample(4,4)],[sample(16,16)]],16))hash.update(mip);
  assert.equal(hash.digest("hex"),"0ddc51a3421da3e9e5d30be0802f42926f24e6ce37e996ac187ec857147c1632");
});
