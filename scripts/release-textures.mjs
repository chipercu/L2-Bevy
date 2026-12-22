// Transport only. The Rust tool selects, encodes and verifies GPU profiles.
import {existsSync} from "node:fs";
import {fileURLToPath} from "node:url";
import path from "node:path";
import {spawnSync} from "node:child_process";
const worker=fileURLToPath(new URL("../.local/editor-tools/asset-index.exe",import.meta.url));
function invoke(cwd,mode,input,env=process.env){
  const r=spawnSync(worker,[mode],{cwd,input,env,windowsHide:true,maxBuffer:128*1024*1024});
  if(r.error)throw r.error;
  if(r.status!==0)throw Error(r.stderr.toString().trim());
  return r.stdout;
}
export function findEncoder(project){
  if(!process.env.L2_KTX_CLI&&!existsSync(path.join(project,".local/editor-tools/ktx-4.4.2/bin/ktx.exe")))return;
  return invoke(project,"--ktx-version").toString()||undefined;
}
export function* gpuVariants(project,exe,name,source,usage="color"){
  if(!exe||!name.endsWith(".ktx2"))return;
  const data=invoke(project,"--gpu-"+usage,source,{...process.env,L2_KTX_CLI:exe});
  for(let i=0;i<data.length;){
    const end=data.indexOf(10,i);
    if(end<0)throw Error("Incomplete GPU response");
    const [folder,size]=data.toString("ascii",i,end).split(" ");
    i=end+1;
    const n=Number(size);
    if(!Number.isSafeInteger(n)||n<=0||i+n>data.length)throw Error("Invalid GPU packet");
    yield [folder+"/"+name,data.subarray(i,i+n)];
    i+=n;
  }
}
