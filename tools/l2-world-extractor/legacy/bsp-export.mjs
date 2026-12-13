import { openPackage } from "./unreal-package.mjs";
import { collectBrushes } from "./bsp-brush.mjs";
import { pathToFileURL } from "node:url";
import { readFileSync, writeFileSync } from "node:fs";
import { createHash } from "node:crypto";

export function buildEditableBsp(pkg, sourceSha256) {
  const levels = pkg.exports.flatMap((e,i)=>pkg.objectName(e.classRef).split(".").pop()==="Level"?[i+1]:[]);
  if(levels.length!==1) throw new Error("Expected exactly one Level");
  const report=collectBrushes(pkg,levels[0]);
  if(!report.complete || !report.brushes.length) throw new Error("Incomplete BSP: "+JSON.stringify(report.errors));
  return {...report,sourceSha256,coordinateSystem:"UE source units",csgOrderVerified:false,transformsVerified:false};
}
if(process.argv[1] && import.meta.url===pathToFileURL(process.argv[1]).href) {
  const [input,output,...extra]=process.argv.slice(2);
  if(!input || !output || extra.length || !output.toLowerCase().endsWith(".json")) throw new Error("Usage: node legacy/bsp-export.mjs map.unr new-output.json");
  const digest=()=>createHash("sha256").update(readFileSync(input)).digest("hex");
  const hash=digest();
  const report=buildEditableBsp(openPackage(input),hash);
  if(digest()!==hash) throw new Error("Source changed during extraction");
  writeFileSync(output,JSON.stringify(report,null,2)+"\n",{flag:"wx"});
  console.log("Exported "+report.brushes.length+" experimental brushes");
}
