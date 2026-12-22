import test from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import os from "node:os";
import {createHash} from "node:crypto";
import {exportEnvironment,exportHeight,exportWorld,levelLamps} from "./export-world.mjs";
import {buildHeights,needsBuild} from "./build-assets.mjs";
import {publishCollection} from "./content-tree.mjs";
import {buildLibrary} from "./asset-batch.mjs";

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

test("native terrain export preserves original heights and rejects mismatched sources",async t=>{
  const {clientRoot,clientFile}=await import("./client-sources.mjs");
  const client=clientRoot(),exe=".local/editor-tools/asset-index.exe";
  const maps=["17_22","17_23"];
  if(!client||!fs.existsSync(exe)||!["Maps/SkyLevel.unr",...maps.flatMap(id=>[
    "Maps/"+id+".unr","Textures/T_"+id+".utx"
  ])].every(f=>fs.existsSync(clientFile(f,client))))return t.skip("Original regions and asset-index required");
  const {openPackage}=await import("../tools/l2-world-extractor/legacy/unreal-package.mjs");
  const {extractTerrainFromUnr}=await import("../tools/l2-world-extractor/legacy/height-from-unr.mjs");
  const root=fixture(t);
  put(root,".local/editor-settings.ini","[sources]\nroot="+client+"\n");
  put(root,exe,fs.readFileSync(exe));
  const expected=maps.map(id=>{
    const result=extractTerrainFromUnr({client,unrFile:clientFile("Maps/"+id+".unr",client)});
    assert.ok(result.ok,result.error);
    return result.bin;
  });
  const read=name=>openPackage(clientFile(name,client)).data;
  const map=read("Maps/17_22.unr"),wrong=read("Textures/T_17_23.utx");
  assert.throws(()=>exportHeight(root,"17_22",map,wrong),/height texture/);
  assert.throws(()=>exportHeight(root,"17_23",map,wrong),/region mismatch/);
  const name=id=>"content/Maps/"+id+"/Terrain/height.bin";
  put(root,name(maps[0]),"original");
  const regions=maps.map((id,i)=>({id,heightHash:createHash("sha256").update(expected[i]).digest("hex")}));
  const placements="content/Maps/placements.json";
  put(root,placements,JSON.stringify({regions:[regions[0],{...regions[1],heightHash:"0".repeat(64)}]}));
  assert.throws(()=>exportWorld(root),/17_23/);
  assert.equal(fs.readFileSync(path.join(root,name(maps[0])),"utf8"),"original");
  assert.deepEqual(fs.readdirSync(path.join(root,"temp")),[]);
  put(root,placements,JSON.stringify({regions}));
  exportWorld(root);
  for(const [i,id] of maps.entries())assert.deepEqual(fs.readFileSync(path.join(root,name(id))),expected[i]);
  assert.deepEqual(fs.readdirSync(path.join(root,"temp")),[]);
});

test("native environment agrees with Level order and rejects invalid sky or swapped maps",async t=>{
  const {clientRoot,clientFile}=await import("./client-sources.mjs");
  const client=clientRoot(),exe=".local/editor-tools/asset-index.exe",maps=["17_22","17_23"];
  const files=["SkyLevel",...maps].map(id=>"Maps/"+id+".unr");
  if(!client||!fs.existsSync(exe)||!files.every(f=>fs.existsSync(clientFile(f,client))))
    return t.skip("Original UNR packages and asset-index required");
  const {openPackage}=await import("../tools/l2-world-extractor/legacy/unreal-package.mjs");
  const {readLevelActors}=await import("../tools/l2-world-extractor/legacy/bsp-level.mjs");
  const {readExportObject}=await import("../tools/l2-world-extractor/legacy/unreal-props.mjs");
  const [sky,...levels]=files.map(f=>openPackage(clientFile(f,client)));
  const payloads=levels.map(p=>p.data);
  const rows=[];
  for(const pkg of levels){
    const ref=pkg.exports.findIndex(e=>pkg.objectName(e.classRef)==="Engine.Level")+1;
    const actors=readLevelActors(pkg,ref).actorRefs.flatMap(id=>{
      const e=pkg.exports[id-1];
      if(!["Engine.Light","Engine.ZoneInfo"].includes(pkg.objectName(e.classRef)))return [];
      return [{...readExportObject(pkg,e),id}];
    });
    const zones=new Map(actors.filter(a=>a.shortClass==="ZoneInfo").map(a=>[a.name,a.props]));
    const expected=actors.filter(a=>a.shortClass==="Light").map(({id,props:p})=>{
      const zone=zones.get(p.Region.Zone);
      assert.equal(zone.Region.ZoneNumber,p.Region.ZoneNumber);
      const {x,y,z}=p.Location;
      const line=[x,y,z,p.LightRadius??64,p.LightBrightness??64,p.LightHue??0,p.LightSaturation??255,
        p.LightType??1,p.Region.ZoneNumber,zone.AmbientBrightness??0,+!!p.bCorona].join(" ");
      rows.push(line);
      return [id,line];
    });
    assert.deepEqual(levelLamps(".",pkg.data),expected);
  }
  const expected=Buffer.from(JSON.stringify({schema:1,maps,rows})+"\n");
  assert.deepEqual(exportEnvironment(".",sky.data,payloads),expected);
  assert.throws(()=>exportEnvironment(".",payloads[0],payloads),/SkyLevel/);
  assert.throws(()=>exportEnvironment(".",sky.data,payloads.toReversed()),/region mismatch/);
  const root=fixture(t);
  put(root,exe,fs.readFileSync(exe));
  put(root,".local/editor-settings.ini","[sources]\nroot="+client+"\n");
  put(root,"content/Maps/placements.json","unrelated");
  assert.deepEqual(exportWorld(root,{environmentOnly:true}),["environment.json"]);
  assert.deepEqual(fs.readFileSync(path.join(root,"content/Maps/environment.json")),expected);
  assert.deepEqual(fs.readdirSync(path.join(root,"temp")),[]);
});
