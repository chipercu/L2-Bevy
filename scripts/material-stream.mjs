import {spawn} from "node:child_process";
import path from "node:path";

// One sequential stream per compilation worker. No process for direct bindings.
export async function withMaterialStream(root,job){
  let child,active,failure,closed;
  function stop(error){
    failure??=error;
    active?.reject(failure);
    if(child&&!child.killed)child.kill();
  }
  function start(){
    child=spawn(path.join(root,".local/editor-tools/asset-index.exe"),["--material-stream"],
      {windowsHide:true,stdio:["pipe","pipe","pipe"]});
    let stderr="";
    child.stderr.on("data",b=>{stderr=(stderr+b).slice(-1024);});
    child.on("error",stop);
    child.stdin.on("error",stop);
    child.stdout.on("error",stop);
    child.stdout.on("data",chunk=>{
      const a=active;
      if(!a||chunk.length>a.buffer.length-a.used)return stop(Error("Unexpected material response"));
      chunk.copy(a.buffer,a.used);
      a.used+=chunk.length;
      if(a.used>=4&&a.buffer.readUInt32LE()!==a.buffer.length-4)return stop(Error("Invalid material size"));
      if(a.used===a.buffer.length)a.resolve();
    });
    closed=new Promise(resolve=>child.once("close",code=>{
      if(code!==0||active||!child.stdin.writableEnded)stop(Error(stderr||"Material stream closed"));
      resolve();
    }));
  }
  async function request(data,side){
    if(failure)throw failure;
    if(active||!Number.isInteger(side)||side<1||side>1024||(side&(side-1))||data.length>64*1024*1024)
      throw Error("Invalid material request");
    if(!child)start();
    const buffer=Buffer.allocUnsafe(4+4*(4*side*side-1)/3);
    const header=Buffer.alloc(4);
    header.writeUInt32LE(data.length);
    const timer=setTimeout(()=>stop(Error("Material timeout")),30000);
    try{
      await new Promise((resolve,reject)=>{
        active={resolve,reject,buffer,used:0};
        child.stdin.write(header);
        child.stdin.write(data);
      });
      const levels=[];
      for(let w=side,pos=4;w;w>>=1){
        const end=pos+w*w*4;
        levels.push({w,h:w,pixels:buffer.subarray(pos,end)});
        pos=end;
      }
      return levels;
    }finally{clearTimeout(timer);active=null;}
  }
  try{
    const result=await job(request);
    if(child){
      child.stdin.end();
      await closed;
      if(failure)throw failure;
    }
    return result;
  }catch(error){
    stop(error);
    await closed;
    throw error;
  }
}

export async function completeLevels(request,levels){
  const {w,h,pixels}=levels.at(-1);
  if(w===1&&h===1)return levels;
  if(w!==h||pixels.length!==w*h*4)throw Error("Invalid material level");
  const header=Buffer.alloc(8);
  header.write("MIP1");
  header.writeUInt32LE(w,4);
  const tail=await request(Buffer.concat([header,pixels]),w);
  return [...levels,...tail.slice(1)];
}
