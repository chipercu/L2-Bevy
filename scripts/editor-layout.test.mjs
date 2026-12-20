import test from "node:test";
import assert from "node:assert/strict";
import {mediaFolders,packageObjects} from "../web/media-browser.mjs";
import {modelSlots} from "../web/model-studio.mjs";
import {sectionItems} from "../web/content-browser.mjs";
import {cardLayout} from "../web/material-studio.mjs";
import { layout } from "../web/layout.mjs";

import {startupPolicy} from "../web/startup-policy.mjs";
import {packagesFor,matchesAsset,materialsOf,workspaceHeader,dockHeader} from "../web/workspace.mjs";

import {projection} from "../web/material-preview.mjs";

test("additive black preserves the preview background and ordinary alpha remains independent",()=>{
  let pixels;
  const preview=projection({getContext:()=>({
    createImageData:(w,h)=>({data:new Uint8ClampedArray(w*h*4)}),
    putImageData:image=>{pixels=image.data;}
  })});
  preview.shape("plane");
  const map=new Uint8Array(128*128*4);
  const profile=[0,0,0,0,1,1,0,0,0,0,0,0,1,1,1,0,1,1,1,0,1,0,0,0,0,0,3,0.5];
  const center=(r,a)=>{
    for(let i=0;i<map.length;i+=4){map[i]=r;map[i+3]=a;}
    preview.update(map,profile);
    const j=4*(96*192+96);
    return Array.from(pixels.slice(j,j+4));
  };
  const bg=center(0,255);
  assert(bg[0]>0);
  assert.deepEqual(center(80,0),bg);
  assert.deepEqual(center(80,255),[bg[0]+80,...bg.slice(1)]);
  assert.deepEqual(center(80,128),[bg[0]+40,...bg.slice(1)]);
  profile[26]=2;
  assert.deepEqual(center(80,128),[80,0,0,128]);
});

test("local launch modes override stale browser flags without weakening production",()=>{
  const query="?asset-cache=1&launcher=1&release=1";
  assert.deepEqual(startupPolicy(query,null,false,"editor"),{editor:true,cache:false,launcher:false,release:false});
  assert.deepEqual(startupPolicy("",null,false,"release"),{editor:false,cache:false,launcher:true,release:true});
  assert.throws(()=>startupPolicy("",null,true,"editor"));
  assert.equal(startupPolicy("",{},true,"editor").editor,false);
});
test("workspace tabs and asset filters keep signed material identities",()=>{
  assert.deepEqual([...workspaceHeader().matchAll(/data-page="([^"]+)"/g)].map(m=>m[1]),["world","animation","material","sound","light","model"]);
  assert.match(workspaceHeader(),/Материалы и текстуры/);
  assert.match(workspaceHeader(),/data-editor-settings="open"/);
  assert.equal(dockHeader().match(/data-bottom=/g).length,5);
  assert.doesNotMatch(workspaceHeader()+dockHeader(),/d="undefined"/);
  const a={name:"Stone",material:-7};
  const rows=materialsOf([a,a,{material:7},{}]);
  assert.deepEqual(rows.map(r=>[r.material,r.uses]),[[-7,2],[7,1]]);
  assert(matchesAsset(rows[0],"material"," STON "));
  assert(!matchesAsset(rows[0],"texture","Stone"));
  assert(matchesAsset(rows[1],"all","7"));
});

test("stored layout survives bad data and preserves scene space", () => {
  for (const width of [320, 520, 800, 1280, 1920]) {
    for (const height of [300, 480, 720, 1080]) {
      for (const sizes of [null, {left:-4, right:"x"}, {left:1e9, right:1e9, bottom:1e9}]) {
        const {left, right, bottom} = layout(sizes, width, height);
        assert.ok(width - left - right - 12 >= 240);
        assert.ok(height - bottom - 92 >= 128);
      }
    }
  }
});
test("legacy hidden panels reopen when there are no toggle buttons", () => {
  const hidden = {left:0, right:0, bottom:0};
  assert.deepEqual(layout(hidden, 1280, 720), layout({},1280,720));
});

test("original sources include audio and animation and distinguish same-named packages",()=>{
  const voice={group:"sound",kind:"sound",name:"Voice/A.ogg",bytes:12};
  assert(matchesAsset(voice,"source","a.OGG","Voice"));
  assert(!matchesAsset(voice,"source","a.OGG","Music"));
  assert(matchesAsset(voice,"sound","voice/"));
  assert(matchesAsset({group:"animation",kind:"animation",name:"Animations/A.ukx",bytes:1},"source",""));
  assert(!matchesAsset({group:"model",kind:"mesh",bytes:12,name:"Music/A"},"source",""));
});

test("resource sections separate project materials from world models and external files",()=>{
  const entries=["model","texture","material","animation","sound","source"].map(group=>({a:{group},source:!["model","texture","material"].includes(group)}));
  assert.deepEqual(sectionItems(entries,"material").map(r=>r.a.group),["texture","material"]);
  assert.equal(sectionItems(entries,"world").length,6);
  assert.deepEqual(sectionItems([...entries,{a:{group:"model"},source:true}],"model"),[entries[0]]);
});

test("model inspector shows effective slots including unplaced meshes and overrides",()=>{
  const animation={count:16,fps:30,loopStart:0};
  const registry=new Map([["m",{links:[{slot:0,targetId:"a"},{slot:1,targetId:"b"}]}]]);
  const model={assetId:"m",game:{surfaces:[{slot:0,id:"a",animation}]},overrides:{1:{id:"custom"}}};
  assert.deepEqual(modelSlots(model,registry),[[0,{id:"a",animation}],[1,{id:"custom",animation:undefined}]]);
});

test("media folders use the complete path and expose actual package classes",()=>{
  const files=[{name:"Animations/Fighter.ukx",group:"animation"},{name:"Animations/Fighter2.ukx",group:"animation"},
    {name:"Sounds/Effect.uax",group:"sound"},{name:"Voice/Effect.uax",group:"sound"}];
  assert.deepEqual([...mediaFolders(files,"sound","effect").keys()],["Sounds","Voice"]);
  assert.equal(mediaFolders(files,"animation","FIGHTER2").get("Animations")[0],files[1]);
  const entry=classPath=>({classPath});
  const pkg=entry("Core.Package"),anim=entry("Engine.MeshAnimation"),sound=entry("Engine.Sound"),
    mesh=entry("Engine.SkeletalMesh"),notify=entry("Engine.AnimNotify_AttackShot");
  const table={exports:[pkg,mesh,notify,anim]};
  assert.deepEqual(packageObjects("animation",table),{objects:[mesh,notify,anim],focus:[anim],initial:anim.classPath});
  assert.equal(packageObjects("animation",{exports:[mesh]}).initial,"");
  assert.deepEqual(packageObjects("sound",{exports:[pkg,sound]}).objects,[sound]);
  assert.deepEqual(packageObjects("sound",{exports:[]}).focus,[]);
});

test("package navigation keeps ambiguous names distinct",()=>{
  const files=["Textures/A.utx","SysTextures/a.utx","Other/A.ogg","Maps/B.unr"].map(name=>({name}));
  assert.deepEqual(packagesFor(files,"a.Group.Texture"),files.slice(0,2));
  assert.deepEqual(packagesFor(files,"Missing.Object"),[]);
});

test("inline graph fields make room for taller nodes without changing stored coordinates",()=>{
  const boxes=[
    {id:1,x:0,y:0,w:220,h:264},
    {id:2,x:0,y:170,w:220,h:218},
    {id:3,x:0,y:340,w:220,h:112},
    {id:4,x:236,y:0,w:220,h:180},
    {id:5,x:236,y:400,w:220,h:100}
  ];
  const before=structuredClone(boxes);
  const placed=cardLayout(boxes);
  assert.deepEqual(boxes,before);
  assert.deepEqual(placed,cardLayout([...boxes].reverse()));
  assert.deepEqual([...boxes].map(r=>placed.get(r.id).y),[0,280,514,0,400]);
  assert.deepEqual(cardLayout([...placed.values()]),placed);
});
