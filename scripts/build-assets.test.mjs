import test from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import os from "node:os";
import {createHash} from "node:crypto";
function worker(root,name,command){
  const exe=path.resolve(".local/editor-tools",name+".exe");
  try{return JSON.parse(execFileSync(exe,[command],{cwd:root,windowsHide:true,stdio:"pipe"}));}
  catch(e){throw Error(e.stderr?.toString().trim()||e.message,{cause:e});}
}
const worldWorker=(root,cmd)=>worker(root,"asset-index",cmd);
const needsBuild=root=>worker(root,"l2-build","needs-build");
import {execFileSync} from "node:child_process";
import {publishCollection} from "./content-tree.mjs";
import {buildLibrary} from "./asset-batch.mjs";

function run(root,args,packages,label){
  const worker=path.join(root,".local/editor-tools/asset-index.exe");
  if(!fs.existsSync(worker))throw Error("Сначала запустите scripts/build-asset-index.ps1");
  const input=[];
  for(const data of packages){
    if(!Buffer.isBuffer(data)||data.length<36||data.length>256*1024*1024)throw Error("Размер пакета · "+label);
    const header=Buffer.alloc(4);
    header.writeUInt32LE(data.length);
    input.push(header,data);
  }
  try{
    return execFileSync(worker,args,{
      input:Buffer.concat(input),maxBuffer:1024*1024,windowsHide:true,timeout:30000,stdio:"pipe"
    });
  }catch(e){
    throw Error("Ошибка экспорта · "+label+" · "+(e.stderr?.toString().trim()||e.message),{cause:e});
  }
}

function exportHeight(root,id,map,texture){
  return run(root,["--export-height",id],[map,texture],"высоты "+id);
}

function exportEnvironment(root,sky,levels){
  return run(root,["--export-environment"],[sky,...levels],"окружение");
}

function levelLamps(root,map){
  return JSON.parse(run(root,["--level-lamps"],[map],"освещение BSP"));
}

const buildHeights=root=>worldWorker(root,"--build-heights");
const exportWorld=(root,{environmentOnly=false}={})=>worldWorker(root,environmentOnly?"--export-environment-content":"--export-world");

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
test("native build skips incomplete startup and preserves outputs on failed preflight",t=>{
  const root=fixture(t),exe=path.resolve(".local/editor-tools/l2-build.exe");
  const build=(...args)=>execFileSync(exe,["build",...args],{cwd:root,windowsHide:true,stdio:"pipe"});
  put(root,"assets/world/environment/lights.l2e","previous");
  build("--if-missing");
  assert.throws(()=>build(),/Missing Content input/);
  for(const f of ["Maps/environment.json","Maps/placements.json",".registry/registry.json",
    "Maps/17_22/Terrain/height.bin","Maps/17_23/Terrain/height.bin"])put(root,"content/"+f,"input");
  assert.throws(()=>build("--if-missing"),/zones.bzp1/);
  assert.equal(fs.readFileSync(path.join(root,"assets/world/environment/lights.l2e"),"utf8"),"previous");
});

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

test("offline world build matches sky stream and lights, corrupt sky leaves all outputs untouched",async t=>{
  const {animationArray}=await import("./texture-levels.mjs");
  const {storeLevels,textureDir,levelFile}=await import("./texture-levels.mjs");
  const root=fixture(t),maps=["17_22","17_23"];
  const digest=data=>createHash("sha256").update(data).digest("hex");
  const names=["Textures.WhiteCloud","Textures.Cloud_Final04","Textures.StarField_largeStar02","moon.Default_Moon"];
  const frames=names.map((_,i)=>({w:512,h:512,pixels:Buffer.alloc(512*512*4,32+i)}));
  const records=names.map((name,i)=>{
    const surface={width:512,height:512,levels:1,digest:digest(frames[i].pixels)};
    storeLevels(textureDir(root),surface,frames[i].pixels);
    return {id:String(i+1).repeat(16),path:"L2_Skies."+name,kind:"texture",surface,links:[],dependencies:[]};
  });
  publishCollection(root,"sky",records,{});
  const regions=maps.map(id=>{
    put(root,"content/Maps/"+id+"/Terrain/height.bin",id);
    return {id,heightHash:digest(id)};
  });
  put(root,"content/Maps/placements.json",JSON.stringify({regions}));
  const rows=["-81820 147756 200 15 140 25 100 1 3 80 0"];
  put(root,"content/Maps/environment.json",JSON.stringify({schema:1,maps,rows}));
  const expected=animationArray(frames.map(frame=>[frame]));
  const lights=execFileSync(".local/editor-tools/asset-index.exe",["--environment"],{input:rows[0],windowsHide:true});
  const files=worldWorker(root,"--build-world");
  assert.equal(files.length,4);
  const read=name=>fs.readFileSync(path.join(root,name));
  assert.deepEqual(read("assets/world/environment/lights.l2e"),lights);
  assert.deepEqual(read("assets/world/environment/sky.ktx2"),expected);
  put(root,files[0],"previous");
  fs.writeFileSync(levelFile(textureDir(root),records[3].surface),"broken");
  const before=files.map(read);
  assert.throws(()=>worldWorker(root,"--build-world"),/KTX2/);
  assert.deepEqual(files.map(read),before);
  assert.deepEqual(fs.readdirSync(path.join(root,"temp")),[]);
});

test("native terrain checks authored matrices before writing outputs without Node",t=>{
  const root=fixture(t),exe=path.resolve(".local/editor-tools/asset-index.exe");
  const reference=JSON.parse(fs.readFileSync("scripts/terrain-reference.json"));
  for(const [region,rows] of Object.entries(reference)){
    const layers=rows.map(({ref,mask,u,v})=>({
      Texture:ref,AlphaMap:mask,TerrainMatrix:Object.fromEntries(
        ["XPlane","YPlane","ZPlane","WPlane"].map((name,i)=>[name,{X:u[i],Y:v[i]}]))
    }));
    if(region==="17_23")layers[0].TerrainMatrix.XPlane.X+=0.001;
    put(root,"ref/source/Maps/"+region+"/terrain-layers.json",JSON.stringify([{layers}]));
  }
  assert.throws(()=>execFileSync(exe,["--build-terrain","ref","out"],{
    cwd:root,env:{SystemRoot:process.env.SystemRoot,PATH:""},windowsHide:true,stdio:"pipe"
  }),/Matrix changed 17_23/);
  assert(!fs.existsSync(path.join(root,"out")));
});
