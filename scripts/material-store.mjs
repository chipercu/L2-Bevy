import {plan as validateGraph} from "../web/material-model.mjs";
export function compileGraph(graph){return materialOp("lowerGraph",validateGraph(graph));}
import {materialOp} from "./texture-levels.mjs";
import {materialFile} from "./content-tree.mjs";
import {terrainSlots,config} from "./world-content.mjs";
import {command} from "./bsp-project.mjs";

function check(ok,msg="Неверные данные материала"){if(!ok)throw Error(msg);}
export const library=root=>JSON.parse(materialFile(root,"library"));
const terrainKeys=terrainSlots.map(row=>row.key);
export function assignments({materials,bindings}){
  return materialOp("assignments",{materials,bindings},terrainKeys);
}
function targets(root,state,op){
  const {materials,bindings}=state;
  return JSON.parse(materialFile(root,op,JSON.stringify([{materials,bindings},terrainKeys])));
}
export const bspTargets=(root,state)=>targets(root,state,"bsp-targets");

// Release packaging consumes the same L2TP packet as the local editor.
export function terrainAssets(root){
  const data=command(root,"terrain",{});
  check(data.toString("ascii",0,4)==="L2TP");
  const files=new Map();
  let at=4;
  for(const key of [...Object.keys(config).map(id=>"world/regions/"+id+"/terrain/layers.l2t"),"textures/terrain/diffuse.ktx2"]){
    const n=data.readUInt32LE(at);
    at+=4;
    check(n<=data.length-at);
    files.set(key,data.subarray(at,at+n));
    at+=n;
  }
  check(at===data.length);
  return files;
}
export function overrideImage(root,id){
  const data=materialFile(root,"map",undefined,id);
  return data.length?data:undefined;
}
export function encodeMap(order,size,frame,readImage){
  const {packets,images}=materialOp("encodeMap",size,order,frame);
  const parts=[Buffer.from(packets[0])];
  let bytes=12;
  for(const [i,id] of images.entries()){
    const row=Buffer.from(packets[i+1]);
    parts.push(row);
    bytes+=row.length;
    if(id!==null){
      const image=readImage(id);
      bytes+=image.length;
      parts.push(image);
    }
    check(bytes<=64*1024*1024,"Лимит текстур 64 МиБ");
  }
  return Buffer.concat(parts);
}
