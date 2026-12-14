import {readFileSync,writeFileSync} from 'node:fs';
import {createHash} from 'node:crypto';
import {encodeGeometry} from './bsp-binary.mjs';
const [json,geom,out]=process.argv.slice(2);
if(!out)throw Error('usage: bsp-review-template.mjs editable.json geometry.bsp1 new-review.json');
const report=JSON.parse(readFileSync(json)),geometry=readFileSync(geom);
if(!encodeGeometry(report).equals(geometry))throw Error('geometry mismatch');
const review={geometrySha256:createHash('sha256').update(geometry).digest('hex'),origin:[-81920,147456,0],brushes:report.brushes.map(b=>({ref:b.ref,name:b.name,rawOperation:b.csgOper,sourceProperties:b.sourceProperties,operation:null,affine:null})),materials:[...new Set(report.brushes.flatMap(b=>b.polygons.map(p=>p.materialRef)))].sort((a,b)=>a-b).map(ref=>({ref,texture:null,width:null,height:null}))};
writeFileSync(out,JSON.stringify(review,null,2)+'\n',{flag:'wx'});
