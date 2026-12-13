import {encodeGeometry} from "./bsp-binary.mjs";
import {writeFileSync} from "node:fs";
const polygon={materialRef:-9,flags:4,base:[0,0,0],normal:[0,0,1],textureU:[1,0,0],textureV:[0,1,0],vertices:[[0,0,0],[1,0,0],[0,1,0]]};
const report={schemaVersion:1,complete:true,coordinateSystem:"UE source units",brushes:[{ref:7,orderIndex:0,csgOper:2,polygons:[polygon]},{ref:8,orderIndex:3,csgOper:null,polygons:[{...polygon,materialRef:-10}]}]};
writeFileSync(process.argv[2],encodeGeometry(report),{flag:"wx"});
