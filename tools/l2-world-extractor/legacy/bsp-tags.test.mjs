import test from "node:test";
import assert from "node:assert/strict";
import {readBrushTags} from "./bsp-tags.mjs";
test("bounded Brush tags preserve numeric refs and bool",()=>{
 const data=Buffer.from([...Array(15).fill(0),1,5,1,2,0x83,0,0]);
 const pkg={version:123,license:37,data,names:["None","Brush","Flag"],exports:[{}],imports:[]};
 const result=readBrushTags(pkg,{dataOffset:0,size:data.length});
 assert.equal(result.tags[0].objectRef,1);assert.equal(result.tags[1].boolean,true);
 for(let n=1;n<data.length;n++)assert.throws(()=>readBrushTags(pkg,{dataOffset:0,size:n}));
});

test("Boolean uses declared payload size and preserves opaque bytes",()=>{
 for(const [info,body] of [[0x83,[7]],[0x93,[1,2]],[0x23,[1,2,3,4]],[0xd3,[3,7,8,9]]]){
 const data=Buffer.from([...Array(15).fill(0),2,info,...body,1,5,1,0]);
 const pkg={version:123,license:37,data,names:["None","Brush","Flag"],exports:[{}],imports:[]};
 const result=readBrushTags(pkg,{dataOffset:0,size:data.length});
 assert.equal(result.tags[0].boolean,!!(info&128));assert.equal(result.tags[0].rawHex,Buffer.from(info===0xd3?body.slice(1):body).toString("hex"));assert.equal(result.tags[1].objectRef,1);
 for(let n=1;n<data.length;n++)assert.throws(()=>readBrushTags(pkg,{dataOffset:0,size:n}));
 }
});

test("Salvation 123/37 zero-length Boolean 0xd3 before object link",()=>{
 const data=Buffer.from([...Array(15).fill(0),2,0xd3,0,1,5,1,0]);
 const pkg={version:123,license:37,data,names:["None","Brush","bDynamicActorFilterState"],exports:[{}],imports:[]};
 const r=readBrushTags(pkg,{dataOffset:0,size:data.length});
 assert.equal(r.tags[0].rawHex,"");assert.equal(r.tags[0].boolean,true);assert.equal(r.tags[0].sizeCode,5);assert.equal(r.tags[1].objectRef,1);
 for(let n=1;n<data.length;n++)assert.throws(()=>readBrushTags(pkg,{dataOffset:0,size:n}));
});
