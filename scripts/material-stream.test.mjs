import test from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";
import {execFileSync} from "node:child_process";
import {withMaterialStream,completeLevels} from "./material-stream.mjs";
import {texture2D,animationArray} from "./texture-levels.mjs";

const exe=".local/editor-tools/asset-index.exe";
const options={skip:!fs.existsSync(exe)&&"Build asset-index before running native tests"};

test("Rust preserves authored mips and matches KTX2 bytes for missing levels",options,async()=>{
  await withMaterialStream(".",async request=>{
    let seed=42;
    function level(w){
      const pixels=Buffer.alloc(w*w*4);
      for(let i=0;i<pixels.length;i++){
        seed=(Math.imul(seed,1664525)+1013904223)>>>0;
        pixels[i]=seed>>>24;
      }
      return {w,h:w,pixels};
    }
    for(const w of [2,8,64,256,1024]){
      const source=[level(w),level(w/2)];
      const complete=await completeLevels(request,source);
      assert.deepEqual(complete.slice(0,2),source);
      assert.deepEqual(texture2D(complete),texture2D(source));
    }
    const frames=[[level(128)],[level(128)]],result=[];
    for(const frame of frames)result.push(await completeLevels(request,frame));
    assert.deepEqual(animationArray(result),animationArray(frames));
  });
});

test("repeated framed graphs match standalone maps and compressed pyramids",options,async()=>{
  await withMaterialStream(".",async request=>{
    for(const side of [128,256,128]){
      const data=Buffer.alloc(12+2*32);
      data.write("MAT1");
      data.writeUInt32LE(side,4);
      data.writeUInt32LE(2,8);
      data.set([0,255,255,255],12);
      data.set([51,0,204,32],36);
      data.set([7,0,255,255],44);
      const pixels=execFileSync(exe,["--material-map"],{input:data,windowsHide:true});
      const levels=await request(data,side);
      assert.deepEqual(levels[0].pixels,pixels);
      assert.deepEqual(texture2D(levels),texture2D([{w:side,h:side,pixels}]));
    }
  });
});

test("bad frames terminate the job and the next job can start",options,async()=>{
  await assert.rejects(withMaterialStream(".",request=>request(Buffer.alloc(8),128)));
  await withMaterialStream(".",async request=>{
    const result=await completeLevels(request,[{w:2,h:2,pixels:Buffer.alloc(16)}]);
    assert.equal(result.length,2);
  });
});

test("native KTX2 matches Node byte for byte across Zstd block boundaries",options,async()=>{
  await withMaterialStream(".",async request=>{
    for(const side of [128,512,1024]){
      const header=Buffer.alloc(8);
      header.write("MIP1");
      header.writeUInt32LE(side,4);
      const pixels=Buffer.alloc(side*side*4);
      let seed=43;
      for(let i=0;i<pixels.length;i++){
        seed=(Math.imul(seed,1664525)+1013904223)>>>0;
        pixels[i]=seed>>>24;
      }
      const frame=Buffer.concat([header,pixels]);
      const levels=[{w:side,h:side,pixels}];
      for(const count of [1,2]){
        const result=await request.texture(side,count,false,()=>frame);
        const expected=count===1?texture2D(levels):animationArray([levels,levels]);
        assert.equal(result.alpha,true);
        assert.ok(result.bytes.equals(expected),"KTX2 mismatch "+side+" x "+count);
      }
    }
  });
});

test("native array preserves authored mips and layer alpha policy",options,async()=>{
  await withMaterialStream(".",async request=>{
    const frames=[255,64].map(alpha=>[
      {w:2,h:2,pixels:Buffer.alloc(16,alpha)},
      {w:1,h:1,pixels:Buffer.alloc(4,88)}
    ]);
    const get=i=>Buffer.concat([Buffer.from("RAW1"),Buffer.from([2,0,0,0]),...frames[i].map(m=>m.pixels)]);
    for(const first of [true,false]){
      const output=await request.texture(2,2,first,get);
      assert.equal(output.alpha,!first);
      assert.deepEqual(output.bytes,animationArray(frames));
    }
  });
  await assert.rejects(withMaterialStream(".",request=>request.texture(2,1,false,
    ()=>Buffer.from([82,65,87,49,2,0,0,0]))));
});

test("editor draft and saved material match the original standalone graph",options,async()=>{
  const {materialApi,encodeMap,overrideImage}=await import("./material-store.mjs");
  const {fresh,lower}=await import("../web/material-model.mjs");
  const {exportTemp}=await import("./export-temp.mjs");
  const path=await import("node:path");
  const job=exportTemp(".","materialtest");
  try{
    fs.mkdirSync(path.join(job.dir,path.dirname(exe)),{recursive:true});
    fs.copyFileSync(exe,path.join(job.dir,exe));
    const api=materialApi(job.dir,()=>assert.fail("Unexpected standalone rendering"));
    const graph=fresh();
    graph.size=256;
    for(const route of ["draft","save"]){
      const req={method:"POST",url:"/asset-compiler/materials/"+route,
        async *[Symbol.asyncIterator](){yield Buffer.from(JSON.stringify({graph,id:null,revision:0}));}};
      const result=await api(req,(status,value)=>({status,value}));
      assert.equal(result.status,200,result.value.error);
      const side=route==="draft"?128:graph.size;
      const input=encodeMap(lower(graph).color,side,0);
      const pixels=execFileSync(exe,["--material-map"],{input,windowsHide:true});
      const expected=texture2D([{w:side,h:side,pixels}]);
      const entry=route==="draft"?result.value:result.value.materials[0];
      const {createHash}=await import("node:crypto");
      assert.equal(entry.digest,createHash("sha256").update(expected).digest("hex"));
      if(route==="save")assert.deepEqual(overrideImage(job.dir,entry.digest),expected);
    }
  }finally{job.close();}
});

test("sky array preserves four distinct layers and their sRGB mip chains",options,async()=>{
  const {textureArray}=await import("./material-stream.mjs");
  const codec=await import("./texture-levels.mjs");
  const frames=[13,57,101,207].map((v,i)=>{
    const pixels=Buffer.alloc(512*512*4,v);
    for(let j=0;j<pixels.length;j+=4)pixels[j]=(v+(j>>2)*(i+1))&255;
    return {w:512,h:512,pixels};
  });
  const expected=codec.textureArray(512,frames.map(m=>codec.diffuseChain([m])),true);
  const actual=await textureArray(".",512,frames);
  assert.ok(actual.equals(expected));
  await assert.rejects(textureArray(".",256,frames),/dimensions/);
});
