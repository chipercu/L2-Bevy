import test from 'node:test';
import assert from 'node:assert/strict';
import { diffuseChain, maskChain } from './terrain-mips.mjs';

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
