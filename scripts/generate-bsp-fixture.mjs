// Synthetic local diagnostic geometry, no original assets.
import {mkdir,writeFile} from 'node:fs/promises';
import path from 'node:path';
const dir=process.argv[2];
if(!dir)throw Error('usage: node scripts/generate-bsp-fixture.mjs new-directory');
await mkdir(dir);
const rows=['BSI1'];
for(let x=-2;x<=2;x++)for(let z=-2;z<=2;z++){
 const a=x*128,b=z*128;
 const positions=[a,0,b,a,0,b+20,a+20,0,b];
 const normals=[0,1,0,0,1,0,0,1,0],uv=[0,0,0,1,1,0];
 const buf=Buffer.alloc(8+12+96+12);buf.write('BSM1');buf.writeUInt32LE(1,4);buf.writeInt32LE(-1,8);buf.writeUInt32LE(3,12);buf.writeUInt32LE(3,16);
 [...positions,...normals,...uv].forEach((v,i)=>buf.writeFloatLE(v,20+i*4));
 [0,1,2].forEach((v,i)=>buf.writeUInt32LE(v,116+i*4));
 await writeFile(path.join(dir,`${x}_${z}.bsm1`),buf,{flag:'wx'});
 rows.push(`${x} ${z} ${a} 0 ${b} ${a+20} 0 ${b+20}`);
}
await writeFile(path.join(dir,'index.bsi1'),rows.join('\n')+'\n',{flag:'wx'});
