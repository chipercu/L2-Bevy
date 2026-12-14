import test from "node:test";
import assert from "node:assert/strict";
import { readTextureMetadata } from "./texture-metadata.mjs";
const int=n=>{const b=Buffer.alloc(4);b.writeInt32LE(n);return b;};
const names=["None","Format","USize","VSize","bMasked","bTwoSided","InternalTime"];
function texture(){
  const props=Buffer.concat([Buffer.from([6,0x22]),int(0),Buffer.from([6,0xa2,1]),int(0),Buffer.from([1,1,3,2,0x22]),int(4),Buffer.from([3,0x22]),int(4),Buffer.from([4,0x83,5,3,0])]);
  const stop=props.length+1+4+1+8;
  return Buffer.concat([props,Buffer.from([1]),int(stop),Buffer.from([8]),Buffer.alloc(8),int(4),int(4),Buffer.from([2,2])]);
}
test("bool tags without payload and one DXT1 mip",()=>{
  const b=texture(),r=readTextureMetadata(b,names,{offset:0,size:b.length},123,0);
  assert.deepEqual(r.tags,{Format:3,USize:4,VSize:4,bMasked:true,bTwoSided:false});
  assert.deepEqual(r.mips,[{width:4,height:4,bytes:8}]);
  assert.equal(r.formatSizeChecked,true);
});
test("reject truncated mip payload and malformed offsets",()=>{
  const b=texture();
  assert.throws(()=>readTextureMetadata(b,names,{offset:0,size:b.length-1},123,0),/truncated/);
  const broken=Buffer.from(b);broken.writeInt32LE(999,b.length-22);
  assert.throws(()=>readTextureMetadata(broken,names,{offset:0,size:broken.length},123,0));
});

test("extended array index is explicitly rejected",()=>{
  const b=texture();b[8]=128;
  assert.throws(()=>readTextureMetadata(b,names,{offset:0,size:b.length},123,0),/extended texture property index/);
});

test("explicit zero-sized bool tag has no payload",()=>{
  const b=texture(),at=b.indexOf(Buffer.from([4,0x83]));
  const x=Buffer.concat([b.subarray(0,at),Buffer.from([4,0xd3,0]),b.subarray(at+2)]);
  const mipOffset=x.length-23;
  x.writeInt32LE(x.readInt32LE(mipOffset)+1,mipOffset);
  const r=readTextureMetadata(x,names,{offset:0,size:x.length},123,0);
  assert.equal(r.tags.bMasked,true);
});
