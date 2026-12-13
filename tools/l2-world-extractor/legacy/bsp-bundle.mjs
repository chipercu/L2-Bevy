import {readFileSync,writeFileSync,mkdirSync,rmSync} from "node:fs";
import {join} from "node:path";
import {pathToFileURL} from "node:url";
import {bindGeometry,verifyBinding} from "./bsp-binding.mjs";
export function exportBundle(sourcePath,jsonPath,directory){
 const source=readFileSync(sourcePath),json=readFileSync(jsonPath);
 const {geometry,binding}=bindGeometry(json,source);
 // Exclusive directory creation prevents overwriting an existing bundle.
 mkdirSync(directory);
 try{
 writeFileSync(join(directory,"editable.json"),json,{flag:"wx"});
 writeFileSync(join(directory,"geometry.bsp1"),geometry,{flag:"wx"});
 writeFileSync(join(directory,"binding.json"),JSON.stringify(binding,null,2)+"\n",{flag:"wx"});
 }catch(e){for(const name of ["editable.json","geometry.bsp1","binding.json"])rmSync(join(directory,name),{force:true});throw e;}
 return binding;
}
export function verifyBundle(sourcePath,directory){
 return verifyBinding(JSON.parse(readFileSync(join(directory,"binding.json"),"utf8")),readFileSync(join(directory,"editable.json")),readFileSync(sourcePath),readFileSync(join(directory,"geometry.bsp1")));
}
if(process.argv[1]&&import.meta.url===pathToFileURL(process.argv[1]).href){
 const [mode,...args]=process.argv.slice(2);
 if(mode==="export"&&args.length===3)console.log(JSON.stringify(exportBundle(...args)));
 else if(mode==="verify"&&args.length===2){verifyBundle(...args);console.log("BSP bundle verified");}
 else throw Error("Usage: bsp-bundle.mjs export map.unr editable.json new-directory | verify map.unr directory");
}
