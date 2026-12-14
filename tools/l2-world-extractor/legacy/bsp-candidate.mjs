import {readFileSync,writeFileSync} from "node:fs";
import {createHash} from "node:crypto";
import {pathToFileURL} from "node:url";
import {encodeGeometry} from "./bsp-binary.mjs";
export function candidateReview(report,geometry,audit,policy,origin=[-81920,147456,0]){
 if(!Array.isArray(origin)||origin.length!==3||!origin.every(Number.isFinite))throw Error('invalid regional origin');
 if(!report.complete||!audit.complete||report.sourceSha256!==audit.sourceSha256||!/^[a-f0-9]{64}$/.test(report.sourceSha256)||audit.version!==123||audit.license!==37)throw Error("incomplete or mismatched source");
 if(!encodeGeometry(report).equals(geometry))throw Error("geometry mismatch");
 if(policy?.rotation!=="assume-zero"||policy?.pivot!=="location-minus-prepivot"||policy?.order!=="level-array"||!policy.operations)throw Error("explicit experimental policy required");
 if(audit.brushes.length!==report.brushes.length)throw Error("brush count mismatch");
 const vec=v=>Array.isArray(v)&&v.length===3&&v.every(Number.isFinite);
 const identity=s=>s&&vec(s.scale)&&s.scale.every(v=>v===1)&&s.shearRate===0;
 const brushes=report.brushes.map((b,i)=>{
 const a=audit.brushes[i],t=a.transform;
 if(a.ref!==b.ref||a.orderIndex!==b.orderIndex||a.modelRef!==b.modelRef||a.polysRef!==b.polysRef)throw Error("brush identity mismatch");
 if(!t||!vec(t.location)||!vec(t.prePivot)||!identity(t.mainScale)||!identity(t.postScale)||t.rotation!==null)throw Error("unsupported candidate transform");
 if(t.rawCsg!==null&&(t.rawCsg.type!==1||!/^[a-f0-9]{2}$/.test(t.rawCsg.rawHex)))throw Error("unsupported CSG tag");
 const raw=t.rawCsg===null?null:parseInt(t.rawCsg.rawHex,16);
 if(raw!==b.csgOper)throw Error("CSG mismatch");
 const key=String(raw),operation=Object.hasOwn(policy.operations,key)?policy.operations[key]:null;
 if(!["union","subtract","intersect"].includes(operation))throw Error("missing CSG decision "+key);
 return {ref:b.ref,operation,affine:[1,0,0,0,1,0,0,0,1,...t.location.map((v,j)=>v-t.prePivot[j])]};
 });
 return {experimental:true,transformsVerified:false,csgOrderVerified:false,policy,sourceSha256:report.sourceSha256,geometrySha256:createHash("sha256").update(geometry).digest("hex"),origin:[...origin],brushes};
}
if(process.argv[1]&&import.meta.url===pathToFileURL(process.argv[1]).href){
 const [report,geometry,audit,policy,out,...extra]=process.argv.slice(2);
 if(!out||extra.length)throw Error("Usage: bsp-candidate.mjs editable.json geometry.bsp1 audit.json policy.json new-candidate.json");
 const json=p=>JSON.parse(readFileSync(p));
 writeFileSync(out,JSON.stringify(candidateReview(json(report),readFileSync(geometry),json(audit),json(policy)),null,2)+"\n",{flag:"wx"});
}
