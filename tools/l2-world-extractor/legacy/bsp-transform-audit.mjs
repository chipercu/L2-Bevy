import {explicitTransform} from "./bsp-scale.mjs";
import {openPackage} from "./unreal-package.mjs";
import {readBrushTags} from "./bsp-tags.mjs";
import {readLevelOrder} from "./bsp-level.mjs";
import {resolveShortModel} from "./bsp-links.mjs";
import {writeFileSync,readFileSync} from "node:fs";
import {createHash} from "node:crypto";
const [input,output,...extra]=process.argv.slice(2);
if(!input||!output||extra.length)throw new Error("Usage: node legacy/bsp-transform-audit.mjs map.unr new-report.json");
const hash=()=>createHash("sha256").update(readFileSync(input)).digest("hex");
const sourceSha256=hash(),pkg=openPackage(input);
const levels=pkg.exports.flatMap((e,i)=>pkg.objectName(e.classRef).split(".").pop()==="Level"?[i+1]:[]);
if(levels.length!==1)throw new Error("Expected one Level");
const order=readLevelOrder(pkg,levels[0]),brushes=[],errors=[];
for(const [orderIndex,ref] of order.brushRefs.entries()){
 try{
 const raw=readBrushTags(pkg,pkg.exports[ref-1]);
 const links=raw.tags.filter(t=>t.name==="Brush"&&t.type===5);
 if(links.length!==1||links[0].objectRef<=0)throw new Error("Invalid Brush link");
 const geometry=resolveShortModel(pkg,links[0].objectRef);
 brushes.push({ref,orderIndex,modelRef:geometry.modelRef,polysRef:geometry.polysRef,polygonCount:geometry.polygons.length,transform:explicitTransform(pkg,raw.tags),...raw});
 }catch(e){errors.push({ref,orderIndex,error:e.message});}
}
if(hash()!==sourceSha256)throw new Error("Source changed");
writeFileSync(output,JSON.stringify({sourceSha256,version:pkg.version,license:pkg.license,levelRef:levels[0],brushes,errors,complete:errors.length===0&&brushes.length>0,transformsVerified:false,csgOrderVerified:false},null,2)+"\n",{flag:"wx"});
if(errors.length||!brushes.length)process.exitCode=1;
