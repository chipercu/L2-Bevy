// Streaming adapter for the release publisher. Rust owns the entire scene layout.
import {spawn} from "node:child_process";
import {fileURLToPath} from "node:url";
const exe=fileURLToPath(new URL("../.local/editor-tools/asset-index.exe",import.meta.url));
export async function* staticAssets(project){
  const child=spawn(exe,["--release-static"],{cwd:project,windowsHide:true,stdio:["ignore","pipe","pipe"]});
  let log="";
  child.stderr.on("data",chunk=>{log=(log+chunk).slice(-4096);});
  const done=new Promise(resolve=>{
    child.once("error",resolve);
    child.once("close",code=>resolve(code));
  });
  let header="",name,usage,data,offset=0;
  try{
    for await(let chunk of child.stdout){
      while(chunk.length){
        if(!data){
          const end=chunk.indexOf(10);
          header+=chunk.toString("ascii",0,end<0?chunk.length:end);
          if(header.length>256)throw Error("Static header size");
          if(end<0)break;
          let size;
          [name,usage,size]=header.split(" ");
          const n=Number(size);
          if(!Number.isSafeInteger(n)||n<1||n>160*1024*1024)throw Error("Static payload size");
          data=Buffer.allocUnsafe(n);
          header="";
          offset=0;
          chunk=chunk.subarray(end+1);
        }
        const n=chunk.copy(data,offset);
        chunk=chunk.subarray(n);
        offset+=n;
        if(offset===data.length){
          yield [name,data,usage];
          data=null;
        }
      }
    }
    const status=await done;
    if(status!==0||data||header)throw Error(log||"Incomplete static scene: "+status);
  }finally{
    if(child.exitCode===null)child.kill();
    await done;
  }
}
