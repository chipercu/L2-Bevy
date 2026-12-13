import http from 'node:http';
import fs from 'node:fs/promises';
import {createHash} from 'node:crypto';
import {validateManifest} from '../web/asset-manifest.mjs';
import {validateRelease} from '../web/client-release.mjs';
import {createReadStream} from 'node:fs';
import path from 'node:path';
import {pipeline} from 'node:stream/promises';
import {productionPath,validateBootstrapRecords} from './production-policy.mjs';
import {inside} from './static-security.mjs';
import {fileURLToPath} from 'node:url';
import {verifySignedRelease} from '../web/release-signature.mjs';
import {validateReleaseFreshness} from '../web/release-freshness.mjs';
if(process.argv.length!==4) throw Error('Usage: node scripts/serve-production.mjs <external-state-directory> <public-key.der>');
const state=await fs.realpath(process.argv[2]);
const project=await fs.realpath(fileURLToPath(new URL('../',import.meta.url)));
const key=await fs.readFile(process.argv[3]);
async function loadActive(){
const active=JSON.parse(await fs.readFile(path.join(state,'active.json'),'utf8'));
if(active.schema!==1||!Number.isSafeInteger(active.sequence)||active.sequence<1||typeof active.releaseVersion!=='string'||typeof active.stage!=='string'||!path.isAbsolute(active.stage)) throw Error('Invalid activation state');
const root=await fs.realpath(active.stage);
if([root,state].some(dir=>inside(project,dir)||inside(dir,project))||inside(root,state)||inside(state,root)) throw Error('Production root must be isolated');
const ready=JSON.parse(await fs.readFile(path.join(root,'.production-ready'),'utf8'));
const envelope=JSON.parse(await fs.readFile(path.join(root,'assets/distribution/release.signed.json'),'utf8'));
const release=await verifySignedRelease(envelope,key);
validateReleaseFreshness(release);
if(active.sequence!==release.sequence||active.releaseVersion!==release.releaseVersion) throw Error('Active release mismatch');
if(ready.schema!==1||!/^[0-9a-f]{64}$/.test(ready.releaseVersion)||release.releaseVersion!==ready.releaseVersion) throw Error('Incomplete production stage');
if(release.schema!==2) throw Error('Expected schema 2');
const snapshot=await validateManifest(release.manifest);
await validateRelease(release,snapshot.version);
const verifiedPaths=new Set();
async function verifyFile(name,record){
  if(productionPath('/'+name)!==name) throw Error('Forbidden production file: '+name);
  if(verifiedPaths.has(name)) return;
  const target=path.join(root,name);
  const real=await fs.realpath(target);
  if(real!==target||!inside(root,real)) throw Error('Invalid production path: '+name);
  const stat=await fs.stat(real);
  if(!stat.isFile()||stat.size!==record.bytes) throw Error('Invalid production file: '+name);
  const hash=createHash('sha256');
  let bytes=0;
  for await(const chunk of createReadStream(real)){hash.update(chunk);bytes+=chunk.length;}
  if(bytes!==record.bytes||hash.digest('hex')!==record.sha256) throw Error('Invalid production file: '+name);
  verifiedPaths.add(name);
}
for(const record of validateBootstrapRecords(release.bootstrap)) await verifyFile(record.name,record);
for(const record of snapshot.index.values()) await verifyFile('assets/distribution/blobs/'+record.sha256.slice(0,2)+'/'+record.sha256,record);
for(const record of release.files) await verifyFile('assets/distribution/releases/'+release.releaseVersion+'/'+record.name,record);
return {root,verifiedPaths,sequence:release.sequence,releaseVersion:release.releaseVersion,expiresAt:release.expiresAt};
}
let current=await loadActive();
let previous=null;
let refreshing=false;
async function refresh(){
  if(refreshing)return;
  refreshing=true;
  try{
    const active=JSON.parse(await fs.readFile(path.join(state,'active.json'),'utf8'));
    if(active.sequence<=current.sequence)return;
    const candidate=await loadActive();
    const latest=JSON.parse(await fs.readFile(path.join(state,'active.json'),'utf8'));
    if(candidate.sequence<=current.sequence||latest.sequence!==candidate.sequence||latest.releaseVersion!==candidate.releaseVersion||await fs.realpath(latest.stage)!==candidate.root)return;
    previous=current;
    current=candidate;
    console.log('Production activated sequence',current.sequence);
  }catch(error){console.error('Production refresh rejected:',error.message);}
  finally{refreshing=false;}
}
const port=Number(process.env.L2_PRODUCTION_PORT??8032);
if(!Number.isInteger(port)||port<0||port>65535) throw Error('Invalid production port');
const types={'.html':'text/html; charset=utf-8','.mjs':'text/javascript; charset=utf-8','.js':'text/javascript; charset=utf-8','.wasm':'application/wasm','.json':'application/json; charset=utf-8','.svg':'image/svg+xml'};
const server=http.createServer({requestTimeout:30000,headersTimeout:10000,maxHeaderSize:16384},async(req,res)=>{
  res.setHeader('X-Content-Type-Options','nosniff');
  res.setHeader('X-Frame-Options','DENY');
  res.setHeader('Referrer-Policy','no-referrer');
  res.setHeader('Cross-Origin-Opener-Policy','same-origin');
  res.setHeader('Cross-Origin-Embedder-Policy','require-corp');
  res.setHeader('Cross-Origin-Resource-Policy','same-origin');
  res.setHeader('Content-Security-Policy-Report-Only',"default-src 'self'; script-src 'self' 'wasm-unsafe-eval'; style-src 'self' 'unsafe-inline'; img-src 'self' data: blob:; worker-src 'self'; connect-src 'self'; object-src 'none'; base-uri 'none'; frame-ancestors 'none'");
  const end=status=>{res.writeHead(status);res.end();};
  if(!['GET','HEAD'].includes(req.method)){res.setHeader('Allow','GET, HEAD');return end(405);}
  if((req.url||'').length>8192)return end(414);
  let name;
  try{name=productionPath(req.url||'/');}catch{return end(400);}
  if(!name)return end(404);
  let selected=current;
  if(Date.now()>=selected.expiresAt)return end(503);
  if(/^assets\/distribution\/(blobs|releases)\//.test(name)&&!selected.verifiedPaths.has(name)){
    if(!previous||Date.now()>=previous.expiresAt||!previous.verifiedPaths.has(name))return end(404);
    selected=previous;
  }
  const {root}=selected;
  try{
    const file=await fs.realpath(path.join(root,name));
    if(!inside(root,file)||file!==path.join(root,name))return end(404);
    const stat=await fs.stat(file);
    if(!stat.isFile())return end(404);
    res.writeHead(200,{'Content-Type':types[path.extname(name)]||'application/octet-stream','Content-Length':stat.size,'Cache-Control':'no-cache'});
    if(req.method==='HEAD')return res.end();
    await pipeline(createReadStream(file),res);
  }catch{if(!res.headersSent&&!res.destroyed)end(404);else res.destroy();}
});
const refreshTimer=setInterval(()=>void refresh(),1000);
refreshTimer.unref();
server.once('close',()=>clearInterval(refreshTimer));
server.setTimeout(30000,socket=>socket.destroy());
server.listen(port,'127.0.0.1',()=>console.log('Production backend: http://127.0.0.1:'+server.address().port+' (TLS reverse proxy required)'));
