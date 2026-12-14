import {inventory} from "./bsp-topology.mjs";
import {openPackage} from "./unreal-package.mjs";
import {readLevelOrder} from "./bsp-level.mjs";
import {readBrushTags} from "./bsp-tags.mjs";
import {resolveShortModel} from "./bsp-links.mjs";
import {explicitTransform} from "./bsp-scale.mjs";
import {encodeGeometry} from "./bsp-binary.mjs";
import {candidateReview} from "./bsp-candidate.mjs";
import {resolve} from "./bsp-resolve.mjs";
import {readFileSync,writeFileSync,mkdirSync,existsSync} from "node:fs";
import {createHash} from "node:crypto";
import path from "node:path";
import {pathToFileURL} from "node:url";
const digest=b=>createHash("sha256").update(b).digest("hex");
export function prepare(pkg,sourceSha256,policy){
 const levels=pkg.exports.flatMap((e,i)=>pkg.objectName(e.classRef).split(".").pop()==="Level"?[i+1]:[]);
 if(levels.length!==1)throw Error("Expected one Level");
 const order=readLevelOrder(pkg,levels[0]),brushes=[],auditBrushes=[],models=new Set();
 for(const [orderIndex,ref] of order.brushRefs.entries()){
 try{
 const raw=readBrushTags(pkg,pkg.exports[ref-1]),transform=explicitTransform(pkg,raw.tags);
 const links=raw.tags.filter(t=>t.name==="Brush"&&t.type===5);
 if(links.length!==1||links[0].objectRef<=0||models.has(links[0].objectRef))throw Error("missing or duplicate model");
 const g=resolveShortModel(pkg,links[0].objectRef);models.add(g.modelRef);
 const c=transform.rawCsg;
 if(c!==null&&(c.type!==1||!/^[a-f0-9]{2}$/.test(c.rawHex)))throw Error("invalid CSG");
 brushes.push({ref,orderIndex,name:pkg.objectName(ref),csgOper:c===null?null:parseInt(c.rawHex,16),sourceProperties:transform,...g});
 auditBrushes.push({ref,orderIndex,modelRef:g.modelRef,polysRef:g.polysRef,transform,...raw});
 }catch(e){throw Error("Brush "+ref+" order "+orderIndex+": "+e.message);}
 }
 const report={schemaVersion:1,complete:true,experimental:true,coordinateSystem:"UE source units",sourceSha256,brushes,csgOrderVerified:false,transformsVerified:false};
 const audit={complete:true,sourceSha256,version:pkg.version,license:pkg.license,brushes:auditBrushes};
 const geometry=encodeGeometry(report),review=candidateReview(report,geometry,audit,policy,policy.origin),{overlay,ops}=resolve(report,geometry,review,true);
 return {report,audit,geometry,review,overlay,ops,topology:inventory(brushes)};
}
if(process.argv[1]&&import.meta.url===pathToFileURL(process.argv[1]).href){
 const [input,policyFile,out,flag,...extra]=process.argv.slice(2);
 if(!out||flag!=="--experimental"||extra.length)throw Error("Usage: bsp-prepare.mjs map.unr policy.json new-directory --experimental");
 if(existsSync(out))throw Error("Destination exists");
 const explicitPolicy=JSON.parse(readFileSync(policyFile,"utf8"));
 // An origin assumed from 17_22 is never silently reused for other regions.
 if(path.parse(input).name.toLowerCase()!=="17_22"&&!Object.hasOwn(explicitPolicy,"origin"))throw Error("Non-17_22 region requires explicit policy.origin [x,y,z]");
 const hash=digest(readFileSync(input)),result=prepare(openPackage(input),hash,explicitPolicy);
 if(digest(readFileSync(input))!==hash)throw Error("Source changed");
 const json=x=>Buffer.from(JSON.stringify(x,null,2)+"\n");
 const files={"topology.json":json(result.topology),"editable.json":json(result.report),"audit.json":json(result.audit),"geometry.bsp1":result.geometry,"candidate.json":json(result.review),"reviewed.bse1":result.overlay,"operations.bin":result.ops};
 const roleReview={experimental:true,geometrySha256:digest(result.geometry),brushes:result.topology.rows.map(r=>({ref:r.ref,classification:r.classification,role:null}))};
 files["roles.review.json"]=json(roleReview);
 const manifest={experimental:true,sourceSha256:hash,files:Object.fromEntries(Object.entries(files).map(([k,v])=>[k,{sha256:digest(v),bytes:v.length}]))};
 // Exclusive destination; manifest written last as completion marker.
 mkdirSync(out);
 for(const [k,v] of Object.entries(files))writeFileSync(path.join(out,k),v,{flag:"wx"});
 writeFileSync(path.join(out,"manifest.json"),json(manifest),{flag:"wx"});
 console.log("Prepared "+result.report.brushes.length+" experimental brushes");
}
