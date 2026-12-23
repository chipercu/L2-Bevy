import {execFileSync} from "node:child_process";
import {fileURLToPath} from "node:url";

export function prepareBsp(op,fields){
  const exe=fileURLToPath(new URL("../.local/editor-tools/asset-index.exe",import.meta.url));
  return JSON.parse(execFileSync(exe,["--bsp-prepare"],{input:JSON.stringify({op,...fields}),windowsHide:true,maxBuffer:256*1024*1024}));
}
export function replayInput(mesh,moves){
  if(!Array.isArray(moves)||moves.length>512||JSON.stringify(moves).length>2*1024*1024)throw Error("Превышен лимит правок");
  const rotation=moves.map(row=>row?.[5]==="rotate"?row.slice(2,5).map(v=>{
    const r=v*Math.PI/180;
    return [Math.sin(r),Math.cos(r)];
  }):null);
  return {source:mesh.points,moves,rotation};
}

import {readFileSync} from "node:fs";
export const config=JSON.parse(readFileSync(new URL("./terrain-reference.json",import.meta.url)));
export const terrainSlots=Object.entries(config).flatMap(([region,list])=>
  list.map(({ref,mask},i)=>({key:"t:"+region+":"+i,region,slot:i,ref,mask})));
