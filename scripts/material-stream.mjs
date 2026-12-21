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
      if(!a||chunk.length>a.limit+4-a.used)return stop(Error("Unexpected material response"));
      if(a.used<4)chunk.copy(a.prefix,a.used,0,4-a.used);
      a.chunks.push(chunk);
      a.used+=chunk.length;
      if(a.used<4)return;
      const n=a.prefix.readUInt32LE();
      if(!n||n>a.limit||a.used>n+4)return stop(Error("Invalid material size"));
      if(a.used===n+4)a.resolve(Buffer.concat(a.chunks,a.used).subarray(4));
    });
    closed=new Promise(resolve=>child.once("close",code=>{
      if(code!==0||active||!child.stdin.writableEnded)stop(Error(stderr||"Material stream closed"));
      resolve();
    }));
  }
  async function exchange(limit,packets,timeout){
    if(failure)throw failure;
    if(active)throw Error("Concurrent material request");
    if(!child)start();
    const timer=setTimeout(()=>stop(Error("Material timeout")),timeout);
    try{
      const response=new Promise((resolve,reject)=>{
        active={resolve,reject,limit,chunks:[],prefix:Buffer.alloc(4),used:0};
      });
      async function send(){
        for(const data of packets){
          if(failure)throw failure;
          if(data.length>64*1024*1024)throw Error("Material too large");
          const header=Buffer.alloc(4);
          header.writeUInt32LE(data.length);
          child.stdin.write(header);
          await new Promise((resolve,reject)=>child.stdin.write(data,e=>e?reject(e):resolve()));
        }
      }
      const [result]=await Promise.all([response,send()]);
      return result;
    }finally{clearTimeout(timer);active=null;}
  }
  const size=side=>{
    if(!Number.isInteger(side)||side<1||side>1024||(side&(side-1)))throw Error("Invalid material size");
    return 4*(4*side*side-1)/3;
  };
  async function request(data,side){
    const length=size(side);
    const buffer=await exchange(length,[data],30000);
    if(buffer.length!==length)throw Error("Incomplete material response");
    const levels=[];
    for(let w=side,pos=0;w;w>>=1){
      const end=pos+w*w*4;
      levels.push({w,h:w,pixels:buffer.subarray(pos,end)});
      pos=end;
    }
    return levels;
  }
  request.texture=async(side,count,firstAlpha,frame)=>{
    const raw=size(side)*count;
    if(!Number.isInteger(count)||count<1||count>256||count*side*side*4>64*1024*1024)
      throw Error("Invalid texture array");
    function* packets(){
      const header=Buffer.alloc(16);
      header.write("KTX1");
      header.writeUInt32LE(side,4);
      header.writeUInt32LE(count,8);
      header.writeUInt32LE(firstAlpha?1:0,12);
      yield header;
      for(let i=0;i<count;i++)yield frame(i);
    }
    const bytes=await exchange(raw+Math.ceil(raw/64)+4096,packets(),120000);
    if(bytes.length<173||bytes.at(-1)>1)throw Error("Invalid KTX2 response");
    return {bytes:bytes.subarray(0,-1),alpha:!!bytes.at(-1)};
  };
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

function baseLevel({w,h,pixels}){
  if(w!==h||pixels.length!==w*h*4)throw Error("Invalid material level");
  const header=Buffer.alloc(8);
  header.write("MIP1");
  header.writeUInt32LE(w,4);
  return Buffer.concat([header,pixels]);
}

export async function textureArray(root,side,frames){
  if(frames.length<2||frames.some(m=>m.w!==side||m.h!==side))throw Error("Invalid texture array dimensions");
  const {bytes}=await withMaterialStream(root,request=>
    request.texture(side,frames.length,false,i=>baseLevel(frames[i])));
  return bytes;
}

export async function completeLevels(request,levels){
  const last=levels.at(-1);
  if(last.w===1&&last.h===1)return levels;
  const tail=await request(baseLevel(last),last.w);
  return [...levels,...tail.slice(1)];
}
