// Read the active entry for offline tools. Only the Rust index writes settings.
import fs from "node:fs";
import path from "node:path";

export function clientRoot(project="."){
  const settings=path.join(project,".local","editor-settings.ini");
  let text;
  try{text=fs.readFileSync(settings,"utf8");}
  catch(e){if(e.code==="ENOENT")return null;throw e;}
  let inSources=false;
  for(const line of text.split(/\r?\n/)){
    const entry=line.trim();
    if(entry.startsWith("[")&&entry.endsWith("]"))inSources=entry==="[sources]";
    if(!inSources||!entry.startsWith("root="))continue;
    const dir=entry.slice(5);
    if(!path.isAbsolute(dir)||/^[/\\]{2}/.test(dir)||dir.split(/[\\/]/).includes("..")||
       (process.platform==="win32"&&!/^[a-z]:[\\/]/i.test(dir)))return null;
    for(let p=dir;;p=path.dirname(p)){
      const meta=fs.lstatSync(p,{throwIfNoEntry:false});
      if(!meta?.isDirectory()||meta.isSymbolicLink())return null;
      if(p===path.dirname(p))break;
    }
    return dir;
  }
  return null;
}

export function clientFile(relative,root=clientRoot()){
  if(!root)return null;
  let file=root;
  for(const name of relative.split("/")){
    if(!name||name==="."||name===".."||/[\\:]/.test(name))return null;
    file=path.join(file,name);
    if(fs.lstatSync(file,{throwIfNoEntry:false})?.isSymbolicLink())return null;
  }
  return file;
}
