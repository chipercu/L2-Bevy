import {test,assert} from './harness.js';
import {contentItems,findContent} from "../../web/content-browser.mjs";

test("the project browser keeps package boundaries, type, aliases and references by ID",()=>{
  const model={id:"aa",kind:"mesh",path:"Town.A.Lamp",file:"Textures/Town.utx",classPath:"Engine.StaticMesh",dependencies:["bb"]};
  const mat={id:"bb",kind:"material",path:"City.G.Stone",file:"Textures/City.utx",classPath:"Engine.Shader",dependencies:[]};
  const pending=contentItems([{group:"model",assetId:"aa",name:model.path},{group:"material",node:mat,name:mat.path}],
    new Map([["aa",model],["bb",mat]]),{rows:[]});
  assert.deepEqual(pending.map(r=>r.dir),["Materials/City/G","StaticMeshes/Town/A"]);
  const rows=contentItems([{group:"model",assetId:"aa",name:model.path},{group:"material",node:mat,name:mat.path},
    {group:"source",catalogId:"id",name:"StaticMeshes/Town.usx"}],
    new Map([["aa",model],["bb",mat]]),{rows:[
      {id:"aa",dir:"StaticMeshes/Town/A",name:"Фонарь"},
      {id:"bb",dir:"Materials/City/G",name:"Stone"}
    ]});
  assert.equal(findContent(rows,{}).length,2);
  assert.equal(findContent(rows,{dir:"StaticMeshes/To"}).length,0);
  assert.equal(findContent(rows,{dir:"StaticMeshes/Town",query:"lamp ФОНАРЬ Town.utx"})[0].id,"aa");
  const [shader]=findContent(rows,{kind:"Shader"});
  assert.deepEqual(shader.used,["aa"]);
  assert.deepEqual(findContent(rows,{ids:new Set(shader.used)})[0].deps,["bb"]);
  assert.equal(findContent(rows,{group:"source",query:"Town"}).length,1);
});

import {animated} from "../../web/material-graph.mjs";

test("only animation reachable from the selected material requires a time slider",()=>{
  const texture={classPath:"Engine.Texture",links:[]};
  const shader={classPath:"Engine.Shader",links:[{targetId:"input"}]};
  const nodes=new Map([["input",texture],["other",{classPath:"Engine.FadeColor"}]]);
  assert(!animated(texture,nodes));
  assert(!animated(shader,nodes));
  for(const name of ["TexPanner","FadeColor","TexOscillator"]){
    nodes.set("input",{classPath:"Engine."+name,links:[]});
    assert(animated(shader,nodes));
  }
  nodes.set("input",shader);
  assert(!animated(shader,nodes));
});
