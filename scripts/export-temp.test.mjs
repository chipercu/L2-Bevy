import {test} from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import os from "node:os";
import {exportTemp,exportFile} from "./export-temp.mjs";
import {placementFile} from "./placement-file.mjs";
import {bspLocalFile} from "./bsp-paths.mjs";

function fixture(t){
  const root=fs.mkdtempSync(path.join(os.tmpdir(),"l2-export-"));
  t.after(()=>fs.rmSync(root,{recursive:true,force:true}));
  return root;
}

test("parallel exports remove only their own files on success and failure",t=>{
  const root=fixture(t),other=exportTemp(root,"trial");
  const file=path.join(root,"result");
  fs.writeFileSync(file,"previous");
  exportFile(root,file,"complete");
  assert.equal(fs.readFileSync(file,"utf8"),"complete");
  assert.throws(()=>exportFile(root,path.join(root,"missing","result"),"incomplete"));
  assert.deepEqual(fs.readdirSync(path.join(root,"temp")),[path.basename(other.dir)]);
  other.close();
  assert.deepEqual(fs.readdirSync(path.join(root,"temp")),[]);
  assert.throws(()=>exportTemp(root,"../content"));
});

test("a replaced work directory is never swept",t=>{
  const root=fixture(t),job=exportTemp(root,"stage");
  fs.renameSync(job.dir,job.dir+"-saved");
  fs.mkdirSync(job.dir);
  assert.throws(()=>job.close(),/changed/);
  assert(fs.existsSync(job.dir));
});

test("editor reads only content even when obsolete exports exist",t=>{
  const root=fixture(t);
  for(const [old,next,read] of [
    ["data/characters/MFighter.glb","content/characters/MFighter.glb",
      ()=>bspLocalFile(root,"/assets/characters/MFighter.glb").file],
    ["data/diagnostics/static-mesh/placements.json","content/Maps/placements.json",
      ()=>placementFile(root)]
  ]){
    for(const name of [old,next]){
      const file=path.join(root,name);
      fs.mkdirSync(path.dirname(file),{recursive:true});
      fs.writeFileSync(file,"test");
      assert.equal(read(),path.join(root,next));
    }
  }
  assert.equal(bspLocalFile(root,"/assets/characters/other.glb"),null);
});
