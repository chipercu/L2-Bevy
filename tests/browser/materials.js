import {test,assert} from './harness.js';
import {fresh,make,lower,frameAt,timeline,sampleUV,types} from '../../web/material-model.mjs';
import {importGraph} from '../../web/material-import.mjs';

test("single playback, intro and looping use the same timeline",()=>{
  const clip={fps:20,count:10,loopStart:0};
  assert.equal(frameAt(clip,0.499),9);
  assert.equal(frameAt(clip,0.5),0);
  assert.equal(frameAt({...clip,loopStart:1},0.5),1);
  assert.equal(frameAt({...clip,loopStart:-1},3),9);
  const doc=fresh(),node=make("animated",1,0,0);
  doc.nodes[0]=node;
  assert.throws(()=>lower(doc));
  node.frames=["a".repeat(64),"b".repeat(64)];
  assert.deepEqual(lower(doc).animation,{fps:10,count:2,loopStart:0});
  node.values[7]=3;assert.throws(()=>lower(doc));
});

test("source UV channels survive alias removal and use separate samples for masked layers",()=>{
  const graph=fresh();
  const tex=make("texture",1,0,0);tex.image="a".repeat(64);
  const coord=make("coordinates",2,0,0,[1]);coord.values=[2];
  const mix=make("combine",3,0,0,[1,2,2]);mix.values=[5,3,1,1];
  graph.nodes=[tex,coord,mix,make("output",4,0,0,[3])];
  const plan=lower(graph);
  assert.equal(plan.secondaryUV,2);assert.deepEqual(plan.layers,[-9,1,3,1]);
  assert.equal(plan.extra[1].at(-1).inputs[1],null);
  const mask=make("coordinates",5,0,0,[1]);mask.values=[1];
  graph.nodes.push(mask);mix.inputs=[2,1,5];
  const triple=lower(graph);
  assert.deepEqual([triple.uvChannel,triple.secondaryUV,triple.maskUV],[2,0,1]);
  assert.deepEqual(triple.layers,[-9,1,3,2]);
  graph.nodes.pop();
  mix.values=[2,3,2,0];mix.inputs=[2,1,null];
  assert.deepEqual(lower(graph).layers,[-8,2,2,0]);
  assert.equal(lower(graph).secondaryUV,0);
  graph.nodes.at(-1).inputs=[2,null];
  assert.equal(lower(graph).uvChannel,2);
});

test("sequence timing preserves hold, fade, end pose and zero-time events",()=>{
  const seq=make("sequence",3,0,0,[1,2]);
  seq.values=[0,1,0,1,1,0,0,0,0];
  assert.equal(timeline(seq,7).values[0],1);
  assert.ok(Math.abs(timeline(seq,21).values[0]-0.4)<1e-6);
  assert.deepEqual(timeline(seq,30).inputs,[2,2,null]);
  assert.deepEqual(timeline(seq).clip,{count:31,fps:15,loopStart:-1});
  seq.values.fill(0);assert.throws(()=>timeline(seq),/событие/);
});

test("a versioned child edit is inlined once and retains the parent's blend mode",async()=>{
  const a={id:"a",kind:"material",path:"P.Red",links:[],packageHash:"1".repeat(64),ref:1,
    ir:{op:"constant",tags:[{name:"Color",value:[0,0,255,128]}]}};
  const parent={id:"b",path:"P.Parent",kind:"material",links:[{property:"Material",targetId:"a"}],
    ir:{op:"blend",tags:[{name:"FrameBufferBlending",value:2}]}};
  const entry={source:{id:a.id,hash:a.packageHash,ref:1},graph:fresh()};
  const before=JSON.stringify(entry),edits=new Map([["a",entry]]);
  const open=()=>importGraph(parent,new Map([["a",a]]),null,null,edits);
  const graph=await open();
  assert.equal(JSON.stringify(entry),before);
  assert.deepEqual(graph.applied,["a"]);
  assert.equal(lower(graph).profile[26],2);
  assert.equal(graph.nodes[0].values[0],"#38cbb0");
  entry.source.ref++;
  assert.deepEqual((await open()).nodes[0].values,["#ff0000",128/255]);
});

test("masked FadeColor, independent reflection, vertex opacity and gain",()=>{
  const doc=fresh(),nodes=doc.nodes;
  const append=(type,inputs,values)=>{
    const n=make(type,nodes.length+1,0,0,inputs);
    if(values)n.values=values;
    nodes.push(n);return n.id;
  };
  const b=append("fadeLinear",[1]),tex=append("texture",[]);
  nodes.at(-1).image="f".repeat(64);
  const combo=append("combine",[tex,b,tex],[5,3,1,1]);
  const env=append("environment",[tex]),reflect=append("specular",[combo,env,1],[2]);
  nodes[1].inputs=[reflect,null];
  const plan=lower(doc);
  assert.deepEqual(plan.layers,[-14,1,5,2]);
  assert.equal(plan.extra.length,4);
  assert.equal(plan.profile[15],-0.5);
  const vertex=append("vertex",[]),alpha=append("channel",[vertex],[3]);
  nodes[1].inputs=[tex,alpha];
  assert.deepEqual(lower(doc).layers,[-15,0,1,0]);
  const second=append("coordinates",[tex],[1]);
  nodes[1].inputs=[append("combine",[tex,tex,second],[5,3,2,1]),null];
  const masked=lower(doc);
  assert.deepEqual(masked.layers,[-9,9,3,2]);
  assert.deepEqual([masked.secondaryUV,masked.maskUV],[0,1]);
  const multi=append("combine",[tex,second,null],[2,3,2,0]);
  nodes[1].inputs=[append("specular",[multi,env,1]),null];
  assert.deepEqual(lower(doc).layers,[-18,2,4,1]);
});

test("a texture shared by distinct UV branches retains its original sample",()=>{
  const doc=fresh(),tex=make("texture",1,0,0);
  tex.image="2".repeat(64);
  const scale=make("scale",2,0,0,[1]);scale.values=[2,3,0,0];
  const pan=make("pan",3,0,0,[2]);pan.values=[0.25,0];
  doc.nodes=[tex,scale,pan,make("multiply",4,0,0,[1,3]),make("output",5,0,0,[4])];
  const plan=lower(doc);
  assert.equal(plan.animation.count/plan.animation.fps,4);
  assert.deepEqual(plan.color.map(n=>n.type),["texture","sampleUV","multiply","output"]);
  assert.deepEqual(sampleUV(plan.color[1],1).values,[2,3,0.5,0,0]);
  assert.deepEqual(tex.values,[1,1,0,0,0]);
  pan.values=[0.25,Math.SQRT2];
  assert.throws(()=>lower(doc),/периода/);
});

test("selecting an event or user texture only compiles the selected branch",async()=>{
  for(const type of ["step","userTexture","trigger"]){
    const doc=fresh(),choice=make(type,4,0,0,[1,3]);
    doc.nodes.push(make("color",3,0,0),choice);
    doc.nodes[1].inputs=[4,null];
    assert.equal(lower(doc).color[0].id,1);
    choice.values=[1];assert.equal(lower(doc).color[0].id,3);
    if(type!=="trigger"){choice.values=[2];assert.throws(()=>lower(doc),/подключите/);}
  }
  const root={id:"m",classPath:"Engine.TexEnvMap",path:"M.NoImage",kind:"material",links:[],ir:{status:"unsupported",tags:[]}};
  await assert.rejects(importGraph(root,new Map()),/текстуру/);
  const doc=await importGraph(root,new Map(),null,null,null,{repair:true});
  assert.throws(()=>lower(doc),/подключите/);
  doc.nodes.push(make("color",3,0,0));doc.nodes[0].inputs=[3];
  assert.equal(lower(doc).profile[3],1);
});

test("independent oscillation axes use the same bounds as the packet reader",()=>{
  const doc=fresh(),wave=make("wave",3,0,0,[1]);
  doc.nodes.push(wave);doc.nodes[1].inputs=[3,null];
  wave.values=[1,3,0.2,1,0.3,0.2,0,0.5,0.75,0.25];
  const plan=lower(doc);
  assert.deepEqual(plan.layers,[-12,13,1,0]);
  assert.deepEqual(plan.profile.slice(0,2),[0.75,0.25]);
  assert.deepEqual(plan.profile.slice(8,12),[0.2,1,0.3,0.2]);
  wave.values[1]=4;assert.throws(()=>lower(doc));
  doc.nodes[2]=make("spin",3,0,0,[1]);doc.nodes[2].values[0]=2;
  assert.deepEqual(lower(doc).layers,[-13,2,1,0]);
});

test("unknown Combiner operations require an explicit choice before saving",async()=>{
  const n={id:"m",kind:"material",classPath:"Engine.Combiner",path:"Broken.C",
    ir:{op:"combine",status:"linked",tags:[]},links:["Material1","Material2"].map(property=>({property,targetId:"x"}))};
  const registry=new Map([["x",{id:"x",kind:"texture",path:"Base",links:[]}]]);
  const image=async()=>({image:"a".repeat(64)});
  await assert.rejects(importGraph(n,registry,image),/операция/);
  const doc=await importGraph(n,registry,image,null,null,{repair:true});
  assert.throws(()=>lower(doc),/Выберите операции/);
  doc.nodes.find(n=>n.type==="combine").values[0]=2;
  assert.equal(lower(doc).color.at(-2).type,"combine");
});

test("native node constraints track the browser schema",async()=>{
  const schema=Object.fromEntries(Object.entries(types).map(([kind,t])=>[kind,[t.ports.length,...t.params.map(([,v,l,h,c])=>typeof v==="string"?"color":[l,h,!!c])]]));
  assert.deepEqual(schema,await (await fetch("../../crates/l2-materials/src/editor/nodes.json")).json());
});
