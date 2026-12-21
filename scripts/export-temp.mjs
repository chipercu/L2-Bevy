import fs from "node:fs";
import path from "node:path";

// One job owns one directory. Never sweep the parent or another running job.
export function exportTemp(root,kind){
  if(!/^[a-z]+$/.test(kind))throw Error("Invalid export kind");
  const base=path.join(fs.realpathSync(root),"temp");
  fs.mkdirSync(base,{recursive:true});
  const parent=fs.lstatSync(base);
  if(!parent.isDirectory()||parent.isSymbolicLink())throw Error("Invalid temp directory");
  const dir=fs.mkdtempSync(path.join(base,kind+"-"));
  const original=fs.lstatSync(dir,{bigint:true});
  return {dir,close(){
    const current=fs.lstatSync(dir,{bigint:true});
    if(fs.realpathSync(base)!==base||!current.isDirectory()||
       current.dev!==original.dev||current.ino!==original.ino)
      throw Error("Export directory changed: "+dir);
    fs.rmSync(dir,{recursive:true,maxRetries:3});
  }};
}

export function exportFile(root,file,bytes){
  const job=exportTemp(root,"stage");
  try{
    const tmp=path.join(job.dir,"output");
    fs.writeFileSync(tmp,bytes,{flag:"wx"});
    fs.renameSync(tmp,file);
  }finally{job.close();}
}
