import assert from 'node:assert/strict';import {rgba} from './textures.mjs';
const decode=(f,data,w=4,h=4)=>rgba({w,h,data},f);
const b=Buffer.alloc(16);b.fill(0x81,0,8);b.writeUInt16LE(0xf800,8);b.writeUInt16LE(0xffff,10);b.writeUInt32LE(0xffffffff,12);const d=decode(7,b);assert.equal(d[3],17);assert.equal(d[7],136);assert.ok(d[0]>0);assert.equal(decode(7,b,1,1).length,4);
b.fill(0);b[0]=255;b[1]=0;b.writeUInt16LE(0xf800,8);assert.deepEqual([...decode(8,b).subarray(0,4)],[255,0,0,255]);b[2]=1;assert.equal(decode(8,b)[3],0);b[0]=0;b[1]=255;b[2]=7;assert.equal(decode(8,b)[3],255);assert.deepEqual([...decode(5,Buffer.from([1,2,3,4]),1,1)],[3,2,1,4]);console.log('Synthetic format tests passed');
