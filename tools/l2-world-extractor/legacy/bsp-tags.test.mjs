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
