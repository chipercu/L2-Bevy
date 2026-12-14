// Explicit reviewed affine and CSG decisions; never guess legacy actor semantics.
import {readFileSync,mkdirSync,writeFileSync} from 'node:fs';
import {createHash} from 'node:crypto';
import path from 'node:path';
import {pathToFileURL} from 'node:url';
import {encodeGeometry} from './bsp-binary.mjs';
export function resolve(report,geometry,review,allowExperimental=false){
 if(review.experimental===true&&!allowExperimental)throw Error('experimental review requires explicit opt-in');
 if(!Buffer.from(encodeGeometry(report)).equals(geometry))throw Error('geometry mismatch');
 if(review.geometrySha256!==createHash('sha256').update(geometry).digest('hex'))throw Error('review digest mismatch');
 if(!Array.isArray(review.origin)||review.origin.length!==3||!review.origin.every(Number.isFinite))throw Error('invalid origin');
 if(!Array.isArray(review.brushes)||review.brushes.length!==report.brushes.length)throw Error('incomplete review');
 const map=new Map(report.brushes.map(b=>[b.ref,b]));
 const overlay=Buffer.alloc(64+100*map.size),ops=Buffer.alloc(map.size);
 overlay.write('BSE1');Buffer.from(review.geometrySha256,'hex').copy(overlay,4);
 review.origin.forEach((v,i)=>overlay.writeDoubleLE(v,36+i*8));overlay.writeUInt32LE(map.size,60);
 // Explicit reviewed order must match exported geometry order; no silent reordering.
 review.brushes.forEach((b,i)=>{
 if(b.ref!==report.brushes[i].ref||!map.delete(b.ref))throw Error('brush order mismatch');
 if(!Array.isArray(b.affine)||b.affine.length!==12||!b.affine.every(Number.isFinite))throw Error('invalid affine');
 const [a,c,d,e,f,g,h,j,k]=b.affine;
 const det=a*(f*k-g*j)-c*(e*k-g*h)+d*(e*j-f*h);
 if(!Number.isFinite(det)||det===0)throw Error('singular affine');
 const op=['union','subtract','intersect'].indexOf(b.operation);if(op<0)throw Error('invalid operation');
 const off=64+i*100;overlay.writeInt32LE(b.ref,off);b.affine.forEach((v,n)=>overlay.writeDoubleLE(v,off+4+n*8));ops[i]=op;
 });
 return {overlay,ops};
}
if(process.argv[1] && import.meta.url===pathToFileURL(process.argv[1]).href){
 const [json,geom,review,dir,flag,...extra]=process.argv.slice(2);
 if(extra.length||(flag!==undefined&&flag!=='--experimental'))throw Error('invalid arguments');
 if(!dir)throw Error('usage: bsp-resolve.mjs editable.json geometry.bsp1 review.json new-directory');
 const result=resolve(JSON.parse(readFileSync(json)),readFileSync(geom),JSON.parse(readFileSync(review)),flag==='--experimental');
 mkdirSync(dir);writeFileSync(path.join(dir,'reviewed.bse1'),result.overlay,{flag:'wx'});writeFileSync(path.join(dir,'operations.bin'),result.ops,{flag:'wx'});
}
