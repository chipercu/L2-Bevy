import test from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import os from "node:os";
import {createHash} from "node:crypto";
import {exportWorld} from "./export-world.mjs";
import {buildHeights,needsBuild} from "./build-assets.mjs";
import {publishCollection,buildLibrary} from "./asset-library.mjs";

function fixture(t){
  const root=fs.mkdtempSync(path.join(os.tmpdir(),"build-assets-"));
  t.after(()=>fs.rmSync(root,{recursive:true,force:true}));
  return root;
}
function put(root,name,data){
  const file=path.join(root,name);
  fs.mkdirSync(path.dirname(file),{recursive:true});
  fs.writeFileSync(file,data);
}
test("export requires an original client and build checks both heights before writing",t=>{
  const root=fixture(t);
  const regions=["17_22","17_23"].map(id=>{
    put(root,"content/Maps/"+id+"/Terrain/height.bin",id);
    return {id,heightHash:createHash("sha256").update(id).digest("hex")};
  });
  put(root,"content/Maps/placements.json",JSON.stringify({regions}));
  assert.throws(()=>exportWorld(root),/клиент/);
  put(root,"content/Maps/17_23/Terrain/height.bin","bad");
  assert.throws(()=>buildHeights(root),/17_23/);
  assert(!fs.existsSync(path.join(root,"assets")));
  assert.equal(needsBuild(root),false);
  put(root,"content/Maps/environment.json","{}");
  put(root,"content/.registry/registry.json","{}");
  assert.equal(needsBuild(root),true);
  put(root,"content/Maps/17_23/Terrain/height.bin","17_23");
  buildHeights(root);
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
  const build=buildLibrary(root);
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
  assert.throws(()=>buildLibrary(root),/manifest differs/);
  assert.equal(fs.readFileSync(path.join(root,"content/.registry/registry.json"),"utf8"),index);
  assert(!fs.existsSync(path.join(root,"assets/registry")));
});

test("an unavailable source never falls back to game files or leaves export scratch",t=>{
  const root=fixture(t);
  put(root,".local/editor-settings.ini","[sources]\nroot="+root+"\n");
  put(root,"assets/world/regions/17_22/terrain/height.bin","obsolete");
  put(root,"content/Maps/17_22/Terrain/height.bin","editor");
  assert.throws(()=>exportWorld(root));
  assert.equal(fs.readFileSync(path.join(root,"content/Maps/17_22/Terrain/height.bin"),"utf8"),"editor");
  assert.deepEqual(fs.readdirSync(path.join(root,"temp")),[]);
  assert(!fs.existsSync(path.join(root,"data")));
});
