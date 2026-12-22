import {spawn} from "node:child_process";
import {once} from "node:events";
import fs from "node:fs";
import {createServer} from "node:net";
import path from "node:path";

// Register shutdown before the fixture registers directory removal.
export function editorFixture(t,env={}){
  let server,port;
  async function stop(){
    if(!server||server.exitCode!==null||server.signalCode!==null)return;
    const done=once(server,"close");
    server.kill();
    await done;
  }
  t.after(stop);
  return async root=>{
    await stop();
    if(!port){
      const listener=createServer();
      listener.listen(0,"127.0.0.1");
      await once(listener,"listening");
      port=listener.address().port;
      await new Promise(resolve=>listener.close(resolve));
    }
    const scripts=path.join(root,"scripts");
    fs.mkdirSync(scripts,{recursive:true});
    const worker=path.join(scripts,"asset-tools.mjs");
    if(!fs.existsSync(worker))fs.writeFileSync(worker,"import "+JSON.stringify(new URL("./asset-tools.mjs",import.meta.url).href)+";");
    server=spawn(path.resolve(".local/editor-tools/l2-editor-server.exe"),[],{
      cwd:root,windowsHide:true,env:{...process.env,...env,VITE_DEV_PORT:String(port)}
    });
    await new Promise((resolve,reject)=>{
      let output="";
      server.once("error",reject);
      server.once("exit",code=>reject(Error("Editor exited "+code+" "+output)));
      server.stderr.on("data",data=>output+=data);
      server.stdout.on("data",data=>{
        output+=data;
        if(output.includes("listen 127.0.0.1:"+port))resolve();
      });
    });
    return "http://127.0.0.1:"+port;
  };
}

import {materialFile} from "./content-tree.mjs";
import {randomUUID} from "node:crypto";
// Thin adapter for standalone tool tests. HTTP requests go directly to asset-index.
export function materialApi(root){
  return (req,reply)=>{
    try{
      const op=req.action==="image"?"asset":req.action;
      const data=materialFile(root,"editor-"+op,req.bytes,randomUUID());
      const result=op==="draft"?JSON.parse(data.subarray(0,data.indexOf(10)))[0]:JSON.parse(data);
      return reply(200,result);
    }catch(e){return reply(e.message.includes("Библиотека изменилась")?409:422,{error:e.message});}
  };
}
