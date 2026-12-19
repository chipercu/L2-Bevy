// Mounted only by the loopback editor. No standalone listener or HTML shell.
import {randomBytes} from "node:crypto";
import {promisify} from "node:util";
import {spawn,execFile} from "node:child_process";
import fs from "node:fs/promises";
import path from "node:path";
import {resolveStatic} from "./static-security.mjs";

export function assetCompiler(project,port,onExport=()=>{}){
  const token=randomBytes(32).toString("hex");
  const base=path.join(project,"data","static-mesh");
  const origin="http://127.0.0.1:"+port;
  let task={state:"idle",log:"",exit:null};
  let child=null;
  let scan;
  async function sources(){
    const exe=path.join(project,"target","editor-tools","asset-index.exe");
    const {stdout}=await promisify(execFile)(exe,[],{cwd:project,windowsHide:true,timeout:15000,maxBuffer:4*1024*1024});
    return stdout.split(/\r?\n/).filter(Boolean).map(line=>{
      const [kind,bytes,name]=line.split("\t");
      return {kind,name,bytes:Number(bytes)};
    });
  }
  function start(kind){
    const mesh=kind==="glb";
    const args=mesh?["tools/l2-world-extractor/static-glb.mjs"]:
      ["-NoProfile","-ExecutionPolicy","Bypass","-File","scripts/prepare-chunks.ps1"];
    const command=mesh?process.execPath:"powershell.exe";
    const job=spawn(command,args,{cwd:project,windowsHide:true,shell:false});
    task={kind,state:"running",log:"",exit:null};
    child=job;
    const append=data=>{task.log=(task.log+data).slice(-65536);};
    for(const stream of [job.stdout,job.stderr])stream.setEncoding("utf8").on("data",append);
    job.on("error",err=>append(err.message));
    job.on("close",code=>{
      task.exit=code;
      task.state=code===0?"done":"failed";
      if(mesh)onExport();
      child=null;
    });
  }
  return async (req,res)=>{
    const reply=(status,body={})=>{
      res.writeHead(status,{"Content-Type":"application/json","Cache-Control":"no-store"});
      res.end(JSON.stringify(body));
    };
    if(req.headers.host!=="127.0.0.1:"+port||
       (req.headers.origin!==undefined&&req.headers.origin!==origin)||
       (req.headers["sec-fetch-site"]&&req.headers["sec-fetch-site"]!=="same-origin"))
      return reply(403);
    if(req.method==="GET"){
      if(req.url==="/asset-compiler/status")return reply(200,{...task,token});
      if(req.url==="/asset-compiler/sources"){
        try{
          scan??=sources().finally(()=>{scan=null;});
          return reply(200,await scan);
        }catch{return reply(503,{error:"Запустите L2 - Run Client для сборки каталога Rust"});}
      }
      const name=/^\/asset-compiler\/(catalog\.json|[a-f0-9]{64}\.glb)$/.exec(req.url)?.[1];
      if(!name)return reply(404);
      try{
        const file=await resolveStatic({base,file:path.join(base,name)});
        if(!file)return reply(403);
        const bytes=await fs.readFile(file);
        res.writeHead(200,{"Content-Type":name.endsWith(".glb")?"model/gltf-binary":"application/json","Cache-Control":"no-store"});
        res.end(bytes);
      }catch(err){
        if(err.code==="ENOENT"&&name==="catalog.json")return reply(200,{schema:1,models:[]});
        return reply(404);
      }
      return;
    }
    if(req.method!=="POST")return reply(405);
    if(req.headers.origin!==origin||req.headers["x-l2-token"]!==token)return reply(403);
    const kind=/^\/asset-compiler\/(terrain|glb)$/.exec(req.url)?.[1];
    if(!kind)return reply(404);
    if(child)return reply(409);
    start(kind);
    reply(202,task);
  };
}
