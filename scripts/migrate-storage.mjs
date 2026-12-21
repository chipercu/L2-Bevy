// Explicit one-time migration. Never overwrite newer Content or local settings.
import fs from "node:fs";
import path from "node:path";
import {pathToFileURL} from "node:url";
import {createHash} from "node:crypto";

export function migrateStorage(root){
  const copied=[];
  function transfer(from,to){
    const source=path.join(root,from),dest=path.join(root,to);
    if(!fs.existsSync(source)||fs.existsSync(dest))return;
    for(const file of [source,dest]){
      for(let p=file;p!==root;p=path.dirname(p)){
        if(path.dirname(p)===p||fs.lstatSync(p,{throwIfNoEntry:false})?.isSymbolicLink())
          throw Error("Unexpected storage path: "+file);
      }
    }
    if(!fs.lstatSync(source).isFile())throw Error("Expected regular file: "+from);
    fs.mkdirSync(path.dirname(dest),{recursive:true});
    fs.copyFileSync(source,dest,fs.constants.COPYFILE_EXCL);
    if(!fs.readFileSync(dest).equals(fs.readFileSync(source)))throw Error("Copy failed: "+to);
    copied.push(to);
  }
  root=path.resolve(root);
  transfer("data/editor-settings.ini",".local/editor-settings.ini");
  transfer("data/characters/MFighter.glb","content/characters/MFighter.glb");
  transfer("data/diagnostics/static-mesh/placements.json","content/Maps/placements.json");
  for(const name of ["ktx.exe","ktx.dll","ktx-jni.dll"]){
    const file="editor-tools/ktx-4.4.2/bin/"+name;
    transfer("data/"+file,".local/"+file);
  }
  const chunks="diagnostics/bsp/17_22/chunks";
  if(fs.existsSync(path.join(root,"data",chunks))){
    for(const name of fs.readdirSync(path.join(root,"data",chunks))){
      if(/^(index\.bsi1|-?\d+_-?\d+\.(bsm1|bcol))$/.test(name))
        transfer("data/"+chunks+"/"+name,"target/"+chunks+"/"+name);
    }
  }
  const placements=path.join(root,"content/Maps/placements.json");
  const regions=fs.existsSync(placements)?JSON.parse(fs.readFileSync(placements)).regions:[];
  for(const id of ["17_22","17_23"]){
    const src="assets/world/regions/"+id+"/terrain/height.bin";
    const dst="content/Maps/"+id+"/Terrain/height.bin";
    const expected=regions.find(r=>r.id===id)?.heightHash;
    const input=path.join(root,fs.existsSync(path.join(root,dst))?dst:src);
    if(expected&&createHash("sha256").update(fs.readFileSync(input)).digest("hex")!==expected)
      throw Error("Height does not match placements: "+id);
    transfer(src,dst);
  }
  return copied;
}
if(process.argv[1]&&pathToFileURL(process.argv[1]).href===import.meta.url)
  console.log("Copied",migrateStorage(process.cwd()).length,"files");
