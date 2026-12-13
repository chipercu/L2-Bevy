import {parentPort,workerData} from 'node:worker_threads';
import {run} from './extract.mjs';
import {exportTextures} from './textures.mjs';
import {createHash} from 'node:crypto';
import fs from 'node:fs';
import path from 'node:path';
const hash=b=>createHash('sha256').update(b).digest('hex');
function texture(a){
 const profile=a.textureProfile==='standard'?'standard':'archive';
 const digest=hash(fs.readFileSync(a.file));
 const key=hash(path.basename(a.file).toLowerCase());
 const dir=path.join(a.output,'.extractor-cache','v2');fs.mkdirSync(dir,{recursive:true});const target=path.join(dir,key+'.json');
 try{const c=JSON.parse(fs.readFileSync(target));if(a.texturePolicy!=='full'&&!(a.texturePolicy==='retry'&&c.records.some(r=>r.error))&&c.digest===digest&&(c.profile??"archive")===profile&&(c.decoder===5||c.records.every(r=>!r.error))&&c.files.every(f=>{const p=path.resolve(a.output,f.path);return p.startsWith(path.resolve(a.output)+path.sep)&&(f.size===undefined?hash(fs.readFileSync(p))===f.hash:fs.statSync(p).size===f.size);})){if(c.files.some(f=>f.size===undefined)){for(const f of c.files)f.size=fs.statSync(path.join(a.output,f.path)).size;fs.writeFileSync(target+'.tmp',JSON.stringify(c));fs.renameSync(target+'.tmp',target);}return {records:c.records,cached:true};}}catch{}
 const records=exportTextures([a.file],a.output,{writeRegistry:false,profile});
 const files=[];for(const r of records){if(r.error)continue;const base=path.join('source','Textures',...r.ref.split('.'));const raw=path.join('raw','Textures',...r.ref.split('.'))+'.bin';for(const f of [...(profile==='archive'?[raw]:[]),base+'.json',base+'.png',...(profile==='archive'||![3,7,8].includes(r.format)?r.mips.map((_,i)=>base+`.mip${i}.bin`):[]),...(r.format===0?[base+'.palette.bin']:[]),...([3,7,8].includes(r.format)?[base+'.dds']:[])])files.push({path:f,size:fs.statSync(path.join(a.output,f)).size});}
 fs.writeFileSync(target+'.tmp',JSON.stringify({digest,records,files,decoder:5,profile}));fs.renameSync(target+'.tmp',target);return {records,cached:false};
}
function execute(a){try{parentPort.postMessage({state:'done',report:a.kind==='texture'?texture(a):run(a)});}catch(e){parentPort.postMessage({state:'error',error:e.message});}}
if(workerData)execute(workerData);else parentPort.on('message',execute);
