import {readFileSync,writeFileSync} from "node:fs";
import {pathToFileURL} from "node:url";
export function encodeGeometry(report,zeroOffsets=null){
 if(report.schemaVersion!==1 || report.complete!==true || report.coordinateSystem!=="UE source units" || !Array.isArray(report.brushes) || !report.brushes.length || report.brushes.length>10000) throw Error("Invalid BSP report");
 const chunks=[Buffer.from("BSP1")];let size=4;
 const add=b=>{size+=b.length;if(size>64*1024*1024)throw Error("Geometry limit");chunks.push(b);};
 const u=v=>{if(!Number.isInteger(v)||v<0||v>0xffffffff)throw Error("Invalid u32");const b=Buffer.alloc(4);b.writeUInt32LE(v);add(b);};
 const i=v=>{if(!Number.isInteger(v)||v< -2147483648||v>2147483647)throw Error("Invalid i32");const b=Buffer.alloc(4);b.writeInt32LE(v);add(b);};
 const vec=v=>{if(!Array.isArray(v)||v.length!==3||!v.every(Number.isFinite))throw Error("Invalid vector");const b=Buffer.alloc(24);v.forEach((x,j)=>{if(x===0&&zeroOffsets)zeroOffsets.push(size+j*8);b.writeDoubleLE(x,j*8);});add(b);};
 u(report.brushes.length);let previous=-1;const refs=new Set();
 for(const b of report.brushes){
 if(b.ref<=0||refs.has(b.ref)||b.orderIndex<=previous||!Array.isArray(b.polygons)||!b.polygons.length||b.polygons.length>100000)throw Error("Invalid brush");
 refs.add(b.ref);previous=b.orderIndex;i(b.ref);u(b.orderIndex);u(b.csgOper===null?0:1);i(b.csgOper??0);u(b.polygons.length);
 for(const p of b.polygons){
 if(!Array.isArray(p.vertices)||p.vertices.length<3||p.vertices.length>4096)throw Error("Invalid polygon");
 i(p.materialRef);u(p.flags);u(p.vertices.length);
 for(const v of [p.base,p.normal,p.textureU,p.textureV,...p.vertices])vec(v);
 }
 }
 return Buffer.concat(chunks,size);
}
if(process.argv[1]&&import.meta.url===pathToFileURL(process.argv[1]).href){
 const [input,output,...extra]=process.argv.slice(2);
 if(!input||!output||extra.length||!output.endsWith(".bsp1"))throw Error("Usage: node bsp-binary.mjs source.json new.bsp1");
 writeFileSync(output,encodeGeometry(JSON.parse(readFileSync(input,"utf8"))),{flag:"wx"});
}

 // JSON.stringify loses the sign of IEEE negative zero. Compare only zero
 // coordinates semantically; all other bytes must match exactly.
export function geometryMatches(report,geometry){
 const offsets=[];const expected=encodeGeometry(report,offsets);
 if(expected.length!==geometry.length)return false;
 for(const offset of offsets){
 if(geometry.readDoubleLE(offset)===0)expected.writeDoubleLE(geometry.readDoubleLE(offset),offset);
 }
 return expected.equals(geometry);
}
