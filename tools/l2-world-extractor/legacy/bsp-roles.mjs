import {readFileSync,writeFileSync} from "node:fs";
import {createHash} from "node:crypto";
import {pathToFileURL} from "node:url";
import {encodeGeometry} from "./bsp-binary.mjs";
export function roles(report,geometry,review){
 if(report.complete!==true||!Array.isArray(report.brushes)||!report.brushes.length||report.brushes.length>10000||review.experimental!==true||review.geometrySha256!==createHash("sha256").update(geometry).digest("hex")||!Array.isArray(review.brushes)||review.brushes.length!==report.brushes.length)throw Error("invalid role review");
 if(!Buffer.from(encodeGeometry(report)).equals(geometry))throw Error("geometry mismatch");
 const seen=new Set();
 return Buffer.from(report.brushes.map((b,i)=>{
 const r=review.brushes[i];if(!Number.isInteger(b.ref)||b.ref<=0||seen.has(b.ref)||r.ref!==b.ref)throw Error("role identity mismatch");
 seen.add(b.ref);if(r.role==="solid")return 0;if(r.role==="surface")return 1;throw Error("unresolved role "+b.ref);
 }));
}
if(process.argv[1]&&import.meta.url===pathToFileURL(process.argv[1]).href){
 const [report,geometry,review,out,...extra]=process.argv.slice(2);
 if(!out||extra.length)throw Error("usage: bsp-roles.mjs editable.json geometry.bsp1 roles.json new-roles.bin");
 const json=p=>JSON.parse(readFileSync(p));writeFileSync(out,roles(json(report),readFileSync(geometry),json(review)),{flag:"wx"});
}
