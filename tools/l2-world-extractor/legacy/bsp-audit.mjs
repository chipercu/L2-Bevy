import {openPackage} from "./unreal-package.mjs";
import {decodePolys} from "./bsp-polys.mjs";
import {collectBrushes} from "./bsp-brush.mjs";
import {readFileSync,writeFileSync} from "node:fs";
import {createHash} from "node:crypto";
const [input,output,...extra]=process.argv.slice(2);
if(!input||!output||extra.length)throw new Error("Usage: node legacy/bsp-audit.mjs map.unr new-audit.json");
const hash=()=>createHash("sha256").update(readFileSync(input)).digest("hex");
const sourceSha256=hash(),pkg=openPackage(input),counts=Object.create(null),errors=[],levels=[];
let polys=0,polygons=0;
for(const [i,e] of pkg.exports.entries()){
 const cls=pkg.objectName(e.classRef).split(".").pop();
 counts[cls]=(counts[cls]??0)+1;
 if(cls==="Level")levels.push(i+1);
 if(cls==="Polys"){try{polygons+=decodePolys(pkg,e).length;polys++;}catch(e){errors.push({ref:i+1,error:e.message});}}
}
let brushes=null;
try{if(levels.length!==1)throw new Error("Expected one Level");const b=collectBrushes(pkg,levels[0]);brushes={count:b.brushes.length,complete:b.complete,errors:b.errors,operations:b.brushes.reduce((a,x)=>(a[String(x.csgOper)]=(a[String(x.csgOper)]??0)+1,a),Object.create(null))};}catch(e){errors.push({stage:"brushes",error:e.message});}
if(hash()!==sourceSha256)throw new Error("Source changed");
const complete=errors.length===0&&polys>0&&brushes?.complete===true&&brushes.count>0;
writeFileSync(output,JSON.stringify({sourceSha256,version:pkg.version,license:pkg.license,counts,polys,polygons,brushes,errors,complete,csgOrderVerified:false,transformsVerified:false},null,2)+"\n",{flag:"wx"});
if(!complete)process.exitCode=1;
