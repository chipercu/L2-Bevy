// Read-only comparison with the saved BSP. Never changes the scene or lighting overrides.
import fs from "node:fs";
import path from "node:path";
import {execFileSync} from "node:child_process";
import {readSource} from "../tools/l2-world-extractor/legacy/bsp-direct.mjs";
import {verifySections} from "../tools/l2-world-extractor/legacy/bsp-saved-sections.mjs";
import {prepareBsp,replayInput} from "./world-content.mjs";
import {png,rgba} from "../tools/l2-world-extractor/textures.mjs";

function levelLamps(root,map){
  const header=Buffer.alloc(4);
  header.writeUInt32LE(map.length);
  return JSON.parse(execFileSync(path.join(root,".local/editor-tools/asset-index.exe"),["--level-lamps"],{
    input:Buffer.concat([header,map]),windowsHide:true,timeout:30000,maxBuffer:1024*1024
  }));
}

export const projectChart=(chart,p)=>prepareBsp("project",{chart,p});
export const containsTriangle=(node,poly,points)=>prepareBsp("contains",{p:node.p,poly,points});

export function inspectLightmaps(root,region,scene){
  let result;
  readSource(region,(model,tree,pkg)=>{
    const {sections}=verifySections(model,tree);
    const exe=path.join(root,".local/editor-tools/asset-index.exe");
    const run=(args,input)=>execFileSync(exe,args,{input,windowsHide:true,maxBuffer:4*1024*1024});
    const {charts:inputs,variants}=JSON.parse(run(["--bsp-lightmaps",region],pkg.data));
    const names=[];
    const rows=levelLamps(root,pkg.data).map(([ref,row])=>{
      names.push(pkg.names[pkg.exports[ref-1].name]);
      return row;
    });
    const installed=path.join(root,"assets/world/environment/lights.l2e");
    const linked=region==="17_22"&&fs.existsSync(installed)&&
      run(["--environment"],rows.join("\n")).equals(fs.readFileSync(installed));
    const surfaces=new Set(),labels={},records=[];
    for(const c of inputs){
      const s=tree.surfaces[c.surface];
      c.key=s.ref+"/"+s.face;
      surfaces.add(c.surface);
      for(const [ref] of c.lamps)labels[ref]=pkg.objectName(ref);
    }
    for(const [i,node] of tree.nodes.entries()){
      if(!surfaces.has(node.surface))continue;
      const r=tree.ranges[i],section=sections[r.section];
      const points=tree.polygons[i].ids.map(id=>tree.positions[id]);
      const uv=points.map((_,k)=>[0,1].map(axis=>tree.data.readFloatLE(section.start+40*(r.start+k)+20+4*axis)*512));
      records.push({surface:node.surface,pair:node.pair,p:node.p,points,uv});
    }
    const {nodes,corners,error,local,sun,height,comparison,charts}=prepareBsp("lights",{
      names,labels,charts:inputs,nodes:records,
      scene:scene&&{...replayInput(scene.mesh,scene.moves),faces:scene.mesh.faces}
    });
    const images=variants.map(([start])=>{
      const data=pkg.data.subarray(start,start+131072);
      const pixels=rgba({w:512,h:512,data},3);
      return png(512,height,pixels.subarray(0,512*height*4)).toString("base64");
    });
    result={model,nodes,corners,error,local,sun,linked,names,images,height,comparison,
      charts};
  });
  return result;
}
