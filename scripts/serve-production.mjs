import {randomBytes,createHash} from 'node:crypto';
import http from 'node:http';
import fs from 'node:fs/promises';
import path from 'node:path';
import {pipeline} from 'node:stream/promises';
import {productionPath} from './production-policy.mjs';
import {inside} from './static-security.mjs';
import {fileURLToPath} from 'node:url';
import {verifyProductionStage,sameFileStat} from './verify-production-stage.mjs';
if(process.argv.length!==4) throw Error('Usage: node scripts/serve-production.mjs <external-state-directory> <public-key.der>');
// IDE-owned processes must not outlive their launching PowerShell.
const ownerPid=process.env.L2_BACKEND_OWNER_PID;
if(ownerPid!==undefined){
  const pid=Number(ownerPid);
  if(!Number.isSafeInteger(pid)||pid<=0||pid!==process.ppid)throw Error('Invalid backend owner PID');
  const checkOwner=()=>{
    try{process.kill(pid,0);}catch(error){
      if(error.code==='ESRCH'){console.error('Production owner exited');process.exit(0);}
    }
  };
  checkOwner();
  setInterval(checkOwner,1000).unref();
}
const state=await fs.realpath(process.argv[2]);
const project=await fs.realpath(fileURLToPath(new URL('../',import.meta.url)));
const key=await fs.readFile(process.argv[3]);
const backendIdentity=createHash('sha256').update(JSON.stringify([state,key.toString('hex')])).digest('hex');
async function readActive(){return JSON.parse(await fs.readFile(path.join(state,'active.json'),'utf8'));}
async function loadActive(active){
if(active.schema!==1||!Number.isSafeInteger(active.sequence)||active.sequence<1||typeof active.releaseVersion!=='string'||typeof active.stage!=='string'||!path.isAbsolute(active.stage)) throw Error('Invalid activation state');
const root=await fs.realpath(active.stage);
if([root,state].some(dir=>inside(project,dir)||inside(dir,project))||inside(root,state)||inside(state,root)) throw Error('Production root must be isolated');
const candidate=await verifyProductionStage(root,key);
if(active.sequence!==candidate.sequence||active.releaseVersion!==candidate.releaseVersion) throw Error('Active release mismatch');
return candidate;
}
const floorPath=path.join(state,'accepted.json');
async function acceptFloor(candidate){
  // Share the activation lock to serialize state writers.
  const lock=path.join(state,'activation.lock');
  await fs.mkdir(lock);
  try{
    let floor;
    let exists=true;
    try{floor=JSON.parse(await fs.readFile(floorPath,'utf8'));}catch(error){if(error.code!=='ENOENT')throw error;exists=false;}
    if(exists&&(!floor||floor.schema!==1||!Number.isSafeInteger(floor.sequence)||floor.sequence<1||!/^[0-9a-f]{64}$/.test(floor.releaseVersion)))throw Error('Invalid accepted release state');
    if(floor&&(candidate.sequence<floor.sequence||(candidate.sequence===floor.sequence&&candidate.releaseVersion!==floor.releaseVersion)))throw Error('Accepted release rollback detected');
    const latest=await readActive();
    if(latest.sequence!==candidate.sequence||latest.releaseVersion!==candidate.releaseVersion||await fs.realpath(latest.stage)!==candidate.root)throw Error('Activation changed during verification');
    if(floor?.sequence===candidate.sequence)return;
    const temp=floorPath+'.'+randomBytes(16).toString('hex')+'.tmp';
    try{
      await fs.writeFile(temp,JSON.stringify({schema:1,sequence:candidate.sequence,releaseVersion:candidate.releaseVersion}),{flag:'wx'});
      await fs.rename(temp,floorPath);
    }finally{await fs.rm(temp,{force:true});}
  }finally{await fs.rmdir(lock);}
}
const initial=await readActive();
let current=await loadActive(initial);
await acceptFloor(current);
const retained=[];
const retentionLimit=3;
for(const entry of (Array.isArray(initial.history)?initial.history:[]).slice(0,retentionLimit)){
  try{
    if(!Number.isSafeInteger(entry?.sequence)||entry.sequence>=current.sequence||retained.some(r=>r.sequence===entry.sequence))continue;
    retained.push(await loadActive(entry));
  }catch(error){console.error('Production history rejected:',error.message);}
}
retained.sort((a,b)=>b.sequence-a.sequence);
function pruneRetained(){
  for(let i=retained.length-1;i>=0;i--)if(Date.now()>=retained[i].expiresAt)retained.splice(i,1);
  retained.splice(retentionLimit);
}
let refreshing=false;
async function refresh(){
  if(refreshing)return;
  refreshing=true;
  try{
    const active=JSON.parse(await fs.readFile(path.join(state,'active.json'),'utf8'));
    if(active.sequence<=current.sequence)return;
    const candidate=await loadActive(active);
    const latest=JSON.parse(await fs.readFile(path.join(state,'active.json'),'utf8'));
    if(candidate.sequence<=current.sequence||latest.sequence!==candidate.sequence||latest.releaseVersion!==candidate.releaseVersion||await fs.realpath(latest.stage)!==candidate.root)return;
    await acceptFloor(candidate);
    retained.unshift(current);
    current=candidate;
    pruneRetained();
    console.log('Production activated sequence',current.sequence);
  }catch(error){console.error('Production refresh rejected:',error.message);}
  finally{refreshing=false;}
}
const port=Number(process.env.L2_PRODUCTION_PORT??8032);
if(!Number.isInteger(port)||port<0||port>65535) throw Error('Invalid production port');
const types={'.html':'text/html; charset=utf-8','.mjs':'text/javascript; charset=utf-8','.js':'text/javascript; charset=utf-8','.wasm':'application/wasm','.json':'application/json; charset=utf-8','.svg':'image/svg+xml'};
const server=http.createServer({requestTimeout:30000,headersTimeout:10000,maxHeaderSize:16384},async(req,res)=>{
  res.setHeader('X-L2-Backend-Identity',backendIdentity);
  res.setHeader('X-Content-Type-Options','nosniff');
  res.setHeader('X-Frame-Options','DENY');
  res.setHeader('Referrer-Policy','no-referrer');
  res.setHeader('Cross-Origin-Opener-Policy','same-origin');
  res.setHeader('Cross-Origin-Embedder-Policy','require-corp');
  res.setHeader('Cross-Origin-Resource-Policy','same-origin');
  res.setHeader('Content-Security-Policy',"object-src 'none'; base-uri 'none'; frame-ancestors 'none'; form-action 'none'; connect-src 'self'; worker-src 'self'; img-src 'self' data: blob:; frame-src 'none'");
  res.setHeader('Content-Security-Policy-Report-Only',"default-src 'self'; script-src 'self' 'wasm-unsafe-eval'; style-src 'self' 'unsafe-inline'; img-src 'self' data: blob:; worker-src 'self'; connect-src 'self'; object-src 'none'; base-uri 'none'; frame-ancestors 'none'; form-action 'none'");
  const end=status=>{res.setHeader('Cache-Control','no-store');res.writeHead(status);res.end();};
  if(!['GET','HEAD'].includes(req.method)){res.setHeader('Allow','GET, HEAD');return end(405);}
  if((req.url||'').length>8192)return end(414);
  let name;
  const versioned=/^\/client\/([1-9][0-9]*)(\/.*)$/.exec(req.url||'/');
  if(versioned&&!Number.isSafeInteger(Number(versioned[1])))return end(400);
  try{name=productionPath(versioned?versioned[2]:req.url||'/');}catch{return end(400);}
  // Version assertions fail closed rather than silently mixing bootstrap releases.
  const expected=req.headers['x-l2-expected-sequence'];
  if(expected!==undefined&&(!/^[1-9][0-9]*$/.test(expected)||!Number.isSafeInteger(Number(expected))))return end(400);
  if(!name)return end(404);
  let selected=current;
  if(versioned){
    pruneRetained();
    selected=[current,...retained].find(snapshot=>snapshot.sequence===Number(versioned[1]));
    if(!selected)return end(404);
    if(!selected.bootstrapBytes.has(name)&&name!=='assets/distribution/release.signed.json')return end(404);
  }
  res.setHeader('X-L2-Release-Sequence',String(selected.sequence));
  if(Date.now()>=selected.expiresAt)return end(503);
  if(/^assets\/distribution\/(blobs|releases|packs)\//.test(name)&&!selected.verifiedPaths.has(name)){
    pruneRetained();
    const older=retained.find(snapshot=>snapshot.verifiedPaths.has(name));
    if(!older)return end(404);
    selected=older;
    res.setHeader('X-L2-Release-Sequence',String(selected.sequence));
  }
  // Retained snapshots must still be fresh after fallback selection.
  if(Date.now()>=selected.expiresAt)return end(503);
  if(expected!==undefined&&Number(expected)!==selected.sequence)return end(409);
  if(!versioned&&name==='index.html'&&req.headers['sec-fetch-mode']==='navigate'){
    const query=(req.url||'').split('?').slice(1).join('?');
    res.writeHead(302,{'Location':'/client/'+selected.sequence+'/index.html'+(query?'?'+query:''),'Cache-Control':'no-store'});
    return res.end();
  }
  if(name==='assets/distribution/release.signed.json'){
    const bytes=selected.descriptorBytes;
    res.writeHead(200,{'Content-Type':types['.json'],'Content-Length':bytes.length,'Cache-Control':'no-store'});
    return res.end(req.method==='HEAD'?undefined:bytes);
  }
  if(selected.bootstrapBytes.has(name)){
    let bytes=selected.bootstrapBytes.get(name);
    if(name==='index.html'){
      const nonce=randomBytes(24).toString('base64');
      const html=bytes.toString('utf8');
      // Only decorate the verified bootstrap tag, never arbitrary markup.
      bytes=Buffer.from(html.replace('<script type="module" src="./bootstrap.mjs">','<script type="module" nonce="'+nonce+'" src="./bootstrap.mjs">'));
      res.setHeader('Content-Security-Policy-Report-Only',"default-src 'self'; script-src 'self' 'wasm-unsafe-eval' 'nonce-"+nonce+"'; style-src 'self' 'unsafe-inline'; img-src 'self' data: blob:; worker-src 'self'; connect-src 'self'; object-src 'none'; base-uri 'none'; frame-ancestors 'none'; form-action 'none'");
      {
        res.setHeader('Content-Security-Policy',res.getHeader('Content-Security-Policy')+"; script-src 'self' 'wasm-unsafe-eval' 'nonce-"+nonce+"'; script-src-attr 'none'");
      }
    }
    res.writeHead(200,{'Content-Type':types[path.extname(name)]||'application/octet-stream','Content-Length':bytes.length,'Cache-Control':'no-store'});
    return res.end(req.method==='HEAD'?undefined:bytes);
  }
  const {root}=selected;
  try{
    const file=await fs.realpath(path.join(root,name));
    if(!inside(root,file)||file!==path.join(root,name))return end(404);
    const handle=await fs.open(file,'r');
    try{
      const stat=await handle.stat({bigint:true});
      if(!sameFileStat(selected.verifiedStats.get(name),stat))return end(503);
      res.writeHead(200,{'Content-Type':types[path.extname(name)]||'application/octet-stream','Content-Length':String(stat.size),'Cache-Control':'no-cache'});
      if(req.method==='HEAD')return res.end();
      await pipeline(handle.createReadStream({autoClose:false}),res);
    }finally{await handle.close();}
  }catch{if(!res.headersSent&&!res.destroyed)end(404);else res.destroy();}
});
const refreshTimer=setInterval(()=>void refresh(),1000);
refreshTimer.unref();
server.once('close',()=>clearInterval(refreshTimer));
server.setTimeout(30000,socket=>socket.destroy());
server.on('error',error=>{
  console.error(error.code==='EADDRINUSE'?'Production port already occupied; inspect the existing listener before stopping it':error.message);
  process.exitCode=1;
  clearInterval(refreshTimer);
});
const host=process.env.L2_PRODUCTION_BIND??'127.0.0.1';
if(!['127.0.0.1','0.0.0.0'].includes(host))throw Error('Invalid production bind address');
server.listen(port,host,()=>console.log('Production backend: http://'+host+':'+server.address().port+' (TLS reverse proxy required)'));
