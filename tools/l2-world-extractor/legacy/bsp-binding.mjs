import {createHash} from "node:crypto";
import {encodeGeometry} from "./bsp-binary.mjs";
const sha=bytes=>createHash("sha256").update(bytes).digest("hex");
export function bindGeometry(jsonBytes,sourceBytes){
 const report=JSON.parse(jsonBytes.toString("utf8"));
 const sourceSha256=sha(sourceBytes);
 if(report.sourceSha256!==sourceSha256)throw Error("UNR source digest mismatch");
 const geometry=encodeGeometry(report);
 return {geometry,binding:{schemaVersion:1,sourceSha256,jsonSha256:sha(jsonBytes),geometrySha256:sha(geometry),geometryBytes:geometry.length}};
}
export function verifyBinding(binding,jsonBytes,sourceBytes,geometry){
 const expected=bindGeometry(jsonBytes,sourceBytes);
 for(const key of Object.keys(expected.binding)){
 if(binding?.[key]!==expected.binding[key])throw Error("BSP binding mismatch: "+key);
 }
 if(!Buffer.isBuffer(geometry)||!geometry.equals(expected.geometry))throw Error("BSP geometry mismatch");
 return true;
}
