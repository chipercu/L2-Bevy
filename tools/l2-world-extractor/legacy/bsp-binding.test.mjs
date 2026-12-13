import {test} from "node:test";
import assert from "node:assert/strict";
import {createHash} from "node:crypto";
import {bindGeometry,verifyBinding} from "./bsp-binding.mjs";
test("bind exact source and derived geometry",()=>{
 const source=Buffer.from("synthetic UNR");
 const report={schemaVersion:1,complete:true,coordinateSystem:"UE source units",sourceSha256:createHash("sha256").update(source).digest("hex"),brushes:[{ref:1,orderIndex:0,csgOper:null,polygons:[{materialRef:-1,flags:0,base:[0,0,0],normal:[0,0,1],textureU:[1,0,0],textureV:[0,1,0],vertices:[[0,0,0],[1,0,0],[0,1,0]]}]}]};
 const json=Buffer.from(JSON.stringify(report));
 const {binding,geometry}=bindGeometry(json,source);
 assert.equal(verifyBinding(binding,json,source,geometry),true);
 assert.throws(()=>verifyBinding(binding,json,Buffer.from("changed"),geometry));
 assert.throws(()=>verifyBinding(binding,Buffer.from(json.toString()+" "),source,geometry));
 const bad=Buffer.from(geometry);bad[bad.length-1]^=1;
 assert.throws(()=>verifyBinding(binding,json,source,bad));
});

import {exportBundle,verifyBundle} from "./bsp-bundle.mjs";
import {mkdtempSync,writeFileSync,rmSync} from "node:fs";
import {tmpdir} from "node:os";
import {join} from "node:path";
test("bundle export and verification",()=>{
 const root=mkdtempSync(join(tmpdir(),"bsp-bundle-"));
 try{
 const source=Buffer.from("synthetic"),src=join(root,"map.unr"),json=join(root,"source.json"),out=join(root,"bundle");
 writeFileSync(src,source);
 writeFileSync(json,JSON.stringify({schemaVersion:1,complete:true,coordinateSystem:"UE source units",sourceSha256:createHash("sha256").update(source).digest("hex"),brushes:[{ref:1,orderIndex:0,csgOper:null,polygons:[{materialRef:-1,flags:0,base:[0,0,0],normal:[0,0,1],textureU:[1,0,0],textureV:[0,1,0],vertices:[[0,0,0],[1,0,0],[0,1,0]]}]}]}));
 exportBundle(src,json,out);assert.equal(verifyBundle(src,out),true);
 assert.throws(()=>exportBundle(src,json,out));
 writeFileSync(join(out,"geometry.bsp1"),"bad");assert.throws(()=>verifyBundle(src,out));
 }finally{rmSync(root,{recursive:true,force:true});}
});
