import {readFileSync,writeFileSync} from "node:fs";
import {createHash} from "node:crypto";
import {pathToFileURL} from "node:url";
import {geometryMatches} from "./bsp-binary.mjs";
export function candidate(report,geometry,openRefs=[]){
 if(report.complete!==true||!Array.isArray(report.brushes)||!report.brushes.length||report.brushes.length>10000||!geometryMatches(report,geometry))throw Error("invalid geometry");
 const seen=new Set();
 const overrides=new Set(openRefs);
 if(overrides.size!==openRefs.length||openRefs.some(x=>!Number.isSafeInteger(x)||x<=0||!report.brushes.some(b=>b.ref===x)))throw Error('invalid surface override');
 return {experimental:true,geometrySha256:createHash("sha256").update(geometry).digest("hex"),policy:"polygon-count hypothesis; not verified UE brush semantics",brushes:report.brushes.map(b=>{
 if(!Number.isInteger(b.ref)||b.ref<=0||seen.has(b.ref)||!Array.isArray(b.polygons)||!b.polygons.length)throw Error("invalid brush");
 seen.add(b.ref);
 return {ref:b.ref,role:b.polygons.length===1||overrides.has(b.ref)?"surface":"solid",...(overrides.has(b.ref)?{reason:"explicit experimental open surface override"}:{})};
 })};
}
if(process.argv[1]&&import.meta.url===pathToFileURL(process.argv[1]).href){
 const [report,geometry,out,flag,...extra]=process.argv.slice(2);
 if(!out||flag!=="--experimental"||extra.some(x=>!/^--surface=[1-9][0-9]*$/.test(x)))throw Error("usage: bsp-role-candidate.mjs editable.json geometry.bsp1 new-review.json --experimental");
 writeFileSync(out,JSON.stringify(candidate(JSON.parse(readFileSync(report)),readFileSync(geometry),extra.map(x=>Number(x.slice(10)))),null,2),{flag:"wx"});
}
