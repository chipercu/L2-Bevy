import http from 'node:http';
import fs from 'node:fs/promises';
import {createReadStream} from 'node:fs';
import path from 'node:path';
import {pipeline} from 'node:stream/promises';
import {productionPath} from './production-policy.mjs';
import {inside} from './static-security.mjs';
import {fileURLToPath} from 'node:url';
import {verifySignedRelease} from '../web/release-signature.mjs';
import {validateReleaseFreshness} from '../web/release-freshness.mjs';
if(process.argv.length!==4) throw Error('Usage: node scripts/serve-production.mjs <external-state-directory> <public-key.der>');
const state=await fs.realpath(process.argv[2]);
const active=JSON.parse(await fs.readFile(path.join(state,'active.json'),'utf8'));
if(active.schema!==1||!Number.isSafeInteger(active.sequence)||active.sequence<1||typeof active.releaseVersion!=='string'||typeof active.stage!=='string'||!path.isAbsolute(active.stage)) throw Error('Invalid activation state');
const root=await fs.realpath(active.stage);
const project=await fs.realpath(fileURLToPath(new URL('../',import.meta.url)));
if([root,state].some(dir=>inside(project,dir)||inside(dir,project))||inside(root,state)||inside(state,root)) throw Error('Production root must be isolated');
const ready=JSON.parse(await fs.readFile(path.join(root,'.production-ready'),'utf8'));
const envelope=JSON.parse(await fs.readFile(path.join(root,'assets/distribution/release.signed.json'),'utf8'));
const release=await verifySignedRelease(envelope,await fs.readFile(process.argv[3]));
validateReleaseFreshness(release);
if(active.sequence!==release.sequence||active.releaseVersion!==release.releaseVersion) throw Error('Active release mismatch');
if(ready.schema!==1||!/^[0-9a-f]{64}$/.test(ready.releaseVersion)||release.releaseVersion!==ready.releaseVersion) throw Error('Incomplete production stage');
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
server.setTimeout(30000,socket=>socket.destroy());
server.listen(port,'127.0.0.1',()=>console.log('Production backend: http://127.0.0.1:'+server.address().port+' (TLS reverse proxy required)'));
