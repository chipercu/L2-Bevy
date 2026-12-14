import {readFileSync,writeFileSync} from 'node:fs';
const [review,out]=process.argv.slice(2);
if(!out)throw Error('usage: bsp-material-catalog.mjs review.json new.bmt1');
const rows=['BMT1'],seen=new Set();
for(const m of JSON.parse(readFileSync(review)).materials){
 if(!Number.isInteger(m.ref)||m.ref< -2147483648||m.ref>2147483647||seen.has(m.ref))throw Error('invalid material ref');
 seen.add(m.ref);
 if(m.texture===null&&m.width===null&&m.height===null)continue;
 if(![m.width,m.height].every(n=>Number.isInteger(n)&&n>0&&n<=16384)||typeof m.texture!=='string'||!m.texture.startsWith('world/bsp/textures/')||!m.texture.endsWith('.png')||!m.texture.split('/').every(s=>/^[a-zA-Z0-9_.-]+$/.test(s)&&s!=='.'&&s!=='..'))throw Error('invalid binding');
 rows.push([m.ref,m.width,m.height,m.texture].join(' '));
}
if(seen.size>10000)throw Error('catalog limit');
writeFileSync(out,rows.join('\n')+'\n',{flag:'wx'});
