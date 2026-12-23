import {test,assert} from './harness.js';
import {importGraph} from "../../web/material-import.mjs";
import {fresh,make,connect,plan,lower,stages} from "../../web/material-model.mjs";

test("dynamic stages are bounded, ordered and never flattened in one input",async()=>{
  const doc=fresh();
  // Test both second-layer stages with their own UV input.
  for(const type of ["overlay","specular"]){
    const layered=fresh();
    layered.nodes.push(make("environment",3,0,0,[1]),make(type,4,0,0,[1,3,1]));
    layered.nodes[1].inputs[0]=4;
    assert.equal(lower(layered).layers[0],type==="overlay"?-3:-1);
    layered.nodes.push(make(type==="overlay"?"specular":"overlay",5,0,0,[4,3,1]));
    layered.nodes[1].inputs[0]=5;
    if(type==="overlay")assert.deepEqual(lower(layered).layers,[-6,0,5,0]);
    else assert.throws(()=>lower(layered),/Порядок/);
  }
  const projected=fresh();
  projected.nodes.push(make("environment",3,0,0,[1]),make("envOpacity",4,0,0,[1,3]));
  projected.nodes[1].inputs[0]=4;
  assert.deepEqual(lower(projected).layers,[-11,0,2,0]);
  projected.nodes[3].inputs[1]=1;
  assert.throws(()=>lower(projected),/TexEnvMap/);
  for(const [i,type] of stages.entries()){
    if(["overlay","specular","envOpacity"].includes(type))continue;
    const input=doc.nodes[1].inputs[0];
    const n=make(type,i+3,12,160,[input,1]);
    doc.nodes.push(n);
    doc.nodes[1].inputs[0]=n.id;
  }
  const {color,normal,profile}=lower(doc);
  assert.equal(profile.length,28);
  assert.deepEqual(color.map(n=>n.type),["color","output"]);
  assert.equal(normal[0].id,1);
  doc.nodes.at(-1).values[0]=0.5;
  assert.throws(()=>lower(doc));
  doc.nodes.at(-1).values[0]=1;
  doc.nodes[1].inputs[1]=3;
  assert.throws(()=>lower(doc),/после смешивания/);
  const root={id:"M",path:"Test.Material",ir:{op:"blend",tags:[{name:"FrameBufferBlending",value:2}]},
    links:[{property:"Material",targetId:"T"}]};
  const nodes=new Map([["T",{id:"T",kind:"texture",path:"Test.Base",links:[]}]]);
  const copy=await importGraph(root,nodes,async()=>({image:"f".repeat(64)}));
  assert.equal(lower(copy).profile[26],2);
  assert.equal(copy.origin,root.path);
  const leaf={...root,ir:{op:"shader",tags:[{name:"AlphaTest",value:true}]},
    links:["Diffuse","Opacity"].map(property=>({property,targetId:"T"}))};
  const leafCopy=await importGraph(leaf,nodes,async()=>({image:"a".repeat(64)}));
  assert.deepEqual(lower(leafCopy).profile.slice(-2),[1,0.5]);
  assert.match(leafCopy.notes[0],/AlphaRef/);
  leaf.ir.tags.push({name:"AlphaRef",value:19});
  const explicit=await importGraph(leaf,nodes,async()=>({image:"a".repeat(64)}));
  assert.deepEqual(lower(explicit).profile.slice(-2),[1,19/255]);
  assert.deepEqual(explicit.notes,[]);
  root.links[0].targetId="missing";
  await assert.rejects(importGraph(root,nodes),/вход/);
});

test("import old TexEnvMap snapshot, keep reflection, mask and alpha cut with blending",async()=>{
  const nodes=new Map();
  function source(id,op,inputs={},values={}){
    const n={id,path:"Test."+id,classPath:"Engine."+id,kind:op?"material":"texture",
      links:Object.entries(inputs).map(([property,targetId])=>({property,targetId})),
      ir:{op,status:"unsupported",tags:Object.entries(values).map(([name,value])=>({name,value}))}};
    nodes.set(id,n);
    return n;
  }
  source("A");source("B");
  const env=source("TexEnvMap","unsupported",{Material:"B"});
  source("Shader","shader",{Diffuse:"A",Specular:"TexEnvMap",SpecularityMask:"A",Opacity:"A"});
  const root=source("FinalBlend","blend",{Material:"Shader"},{AlphaTest:true,AlphaRef:160,FrameBufferBlending:2});
  const image=async n=>({image:n.id.toLowerCase().repeat(64)});
  const graph=await importGraph(root,nodes,image),plan=lower(graph);
  assert.deepEqual(plan.layers,[-1,1,3,0]);
  assert.deepEqual(plan.profile.slice(-2),[4,160/255]);
  assert.equal(graph.nodes.filter(n=>n.type==="texture").length,2);
  assert.equal(plan.extra[1].at(-2).type,"channel");
  assert.equal(plan.extra[0][0].image,"b".repeat(64));
  const shader=nodes.get("Shader");
  shader.links=shader.links.filter(l=>l.property!=="Opacity");
  assert.equal(lower(await importGraph(shader,nodes,image)).profile[26],0);
  const pan=source("TexPanner","pan",{Material:"B"},{PanRate:0.25,PanDirection:[1024,0,256]});
  const combo=source("Combiner","combine",{Material1:"A",Material2:pan.id,Mask:"A"});
  combo.ir.tags=[{name:"CombineOperation",symbol:"CO_AlphaBlend_With_Mask",value:5}];
  assert.deepEqual(lower(await importGraph(combo,nodes,image)).layers,[-2,0.25,3,0]);
  combo.links[1].targetId="B";
  assert.equal(lower(await importGraph(combo,nodes,image)).color.at(-2).type,"combine");
  env.links[0].targetId="Shader";
  await assert.rejects(importGraph(root,nodes,image),/плоскую/);
  env.links.length=0;
  await assert.rejects(importGraph(root,nodes,image),/плоскую/);
});

test("material editor blocks cycles, invalid inputs and out-of-range parameters",()=>{
  const doc=fresh();
  doc.nodes.push(make("mix",3,0,0,[1,1]),make("channel",4,0,0,[3]));
  connect(doc,3,2,0);
  assert.deepEqual(plan(doc).map(n=>n.id),[1,3,2]);
  assert.throws(()=>connect(doc,4,3,2),/Цикл/);
  doc.nodes[2].inputs[2]=4;
  assert.throws(()=>plan(doc),/Цикл/);
  doc.nodes[2].inputs[2]=null;
  doc.nodes[2].values[0]=2;
  assert.throws(()=>plan(doc));
  assert.throws(()=>connect(doc,2,3,0));
});
