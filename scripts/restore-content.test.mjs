import test from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import os from "node:os";
import {createHash} from "node:crypto";
import {migrateStorage} from "./migrate-storage.mjs";
import {restoreHeights,needsRestore} from "./restore-content.mjs";
import {publishCollection,restoreLibrary} from "./asset-library.mjs";

function fixture(t){
  const root=fs.mkdtempSync(path.join(os.tmpdir(),"restore-content-"));
  t.after(()=>fs.rmSync(root,{recursive:true,force:true}));
  return root;
}
function put(root,name,data){
  const file=path.join(root,name);
  fs.mkdirSync(path.dirname(file),{recursive:true});
  fs.writeFileSync(file,data);
}
test("migration is additive, and both heights are verified before restoration",t=>{
  const root=fixture(t);
  const regions=["17_22","17_23"].map(id=>{
    put(root,"assets/world/regions/"+id+"/terrain/height.bin",id);
    return {id,heightHash:createHash("sha256").update(id).digest("hex")};
  });
  put(root,"data/diagnostics/static-mesh/placements.json",JSON.stringify({regions}));
  put(root,"data/editor-settings.ini","old");
  put(root,".local/editor-settings.ini","new");
  assert.equal(migrateStorage(root).length,3);
  assert.deepEqual(migrateStorage(root),[]);
  assert.equal(fs.readFileSync(path.join(root,".local/editor-settings.ini"),"utf8"),"new");
  fs.renameSync(path.join(root,"data"),path.join(root,"archive"));
  fs.renameSync(path.join(root,"assets"),path.join(root,"previous"));
  put(root,"content/Maps/17_23/Terrain/height.bin","bad");
  assert.throws(()=>restoreHeights(root),/17_23/);
  assert(!fs.existsSync(path.join(root,"assets")));
  assert.equal(needsRestore(root),false);
  put(root,"content/Maps/environment.json","{}");
  put(root,"content/.registry/registry.json","{}");
  assert.equal(needsRestore(root),true);
  put(root,"content/Maps/17_23/Terrain/height.bin","17_23");
  restoreHeights(root);
  for(const {id} of regions)
    assert.equal(fs.readFileSync(path.join(root,"assets/world/regions",id,"terrain/height.bin"),"utf8"),id);
  assert(!fs.existsSync(path.join(root,"data")));
});
test("rebuilding the manifest preserves the working revision without data or old assets",t=>{
  const root=fixture(t);
  const rev=publishCollection(root,"staticMesh",[],{models:[]});
  const index=path.join(root,"content/.registry/registry.json");
  const before=fs.readFileSync(index);
  fs.renameSync(path.join(root,"assets"),path.join(root,"previous"));
  const build=restoreLibrary(root);
  assert.deepEqual(fs.readFileSync(index),before);
  assert.equal(JSON.parse(before).current,rev);
  assert.deepEqual(fs.readFileSync(path.join(root,"assets/registry",build+".json")),
                   fs.readFileSync(path.join(root,"previous/registry",build+".json")));
  assert(!fs.existsSync(path.join(root,"data")));
});

test("a different generated manifest cannot become the active version",t=>{
  const root=fixture(t);
  const hash=s=>createHash("sha256").update(s).digest("hex");
  const version=JSON.stringify({schema:1,assets:[],imports:{staticMesh:{models:[]}},build:hash("other build")});
  const current=hash(version),index=JSON.stringify({schema:1,current,versions:[current]});
  put(root,"content/.registry/versions/"+current+".json",version);
  put(root,"content/.registry/registry.json",index);
  assert.throws(()=>restoreLibrary(root),/manifest differs/);
  assert.equal(fs.readFileSync(path.join(root,"content/.registry/registry.json"),"utf8"),index);
  assert(!fs.existsSync(path.join(root,"assets/registry")));
});
