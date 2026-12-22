import {plan as validateGraph} from "../web/material-model.mjs";
export function compileGraph(graph){return materialOp("lowerGraph",validateGraph(graph));}
import {materialOp} from "./texture-levels.mjs";
import {materialFile} from "./content-tree.mjs";
import {terrainSlots,validTerrainKey} from "./world-content.mjs";
import {terrainBuild,terrainPacket} from "./terrain-world.mjs";

function check(ok,msg="Неверные данные материала"){if(!ok)throw Error(msg);}
export const editorInput=(root,id)=>materialFile(root,"input",undefined,id);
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

export function terrainAssets(root,state=library(root)){
  return terrainBuild(root,assignments(state),id=>overrideImage(root,id));
}
export function liveTerrain(root,slot,ref,sample){
  const targets=assignments(library(root));
  if(slot){
    const draft=sample;
    check(validTerrainKey(slot)&&draft?.root===root,"Обновите предпросмотр слоя");
    targets[slot]=draft.entry;
  }
  return terrainPacket(terrainBuild(root,targets,id=>overrideImage(root,id)??(sample?.entry.digest===id?sample.color:sample?.entry.normal===id?sample.detail:undefined)));
}

export function overrideImage(root,id){
  const data=materialFile(root,"map",undefined,id);
  return data.length?data:undefined;
}
export function overrideBsp(root,table,ref){
  const normal=ref>=0x20000000;
  const m=Object.values(table).find(v=>v.ref+(normal?0x10000000:0)===ref);
  const key=normal?m?.normal:m?.digest;
  if(key)return overrideImage(root,key);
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
