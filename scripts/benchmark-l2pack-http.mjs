import http from 'node:http';
import {performance} from 'node:perf_hooks';
import {fileURLToPath} from 'node:url';
import path from 'node:path';
import {encodePack,decodePack} from '../web/l2pack.mjs';
import {sha256} from '../web/asset-manifest.mjs';
export async function benchmarkHttp({count=128,bytes=4096,latencyMs=5,rounds=3,parallelism=6}={}){
 if(!Number.isInteger(parallelism)||parallelism<1||parallelism>32||!Number.isInteger(count)||count<1||count>4096||!Number.isInteger(bytes)||bytes<4||count*(bytes+48)+16>16*1024*1024||!Number.isInteger(latencyMs)||latencyMs<0||latencyMs>1000||!Number.isInteger(rounds)||rounds<1||rounds>20)throw Error('Invalid benchmark configuration');
 const blobs=Array.from({length:count},(_,i)=>{const b=new Uint8Array(bytes);new DataView(b.buffer).setUint32(0,i);return b;});
 const digests=await Promise.all(blobs.map(sha256));
 const packed=await encodePack(blobs),packDigest=await sha256(packed);
 const payloads=new Map(digests.map((d,i)=>['/blob/'+d,blobs[i]]));
 payloads.set('/pack/'+packDigest,packed);
 let requests=0,payloadBytes=0;
 const server=http.createServer((req,res)=>{
  const body=payloads.get(req.url);
  if(req.method!=='GET'||!body){res.writeHead(404).end();return;}
  requests++;payloadBytes+=body.length;
  setTimeout(()=>res.writeHead(200,{'Content-Type':'application/octet-stream','Content-Length':body.length,'Cache-Control':'no-store'}).end(body),latencyMs);
 });
 await new Promise((resolve,reject)=>{server.once('error',reject);server.listen(0,'127.0.0.1',resolve);});
 const base='http://127.0.0.1:'+server.address().port;
 const samples=[];
 async function run(mode){
  requests=0;payloadBytes=0;const start=performance.now();
  async function read(url){const r=await fetch(base+url,{cache:'no-store',signal:AbortSignal.timeout(30000)});if(!r.ok)throw Error('Benchmark HTTP '+r.status);return new Uint8Array(await r.arrayBuffer());}
  if(mode==='blobs'){
   for(const digest of digests)if(await sha256(await read('/blob/'+digest))!==digest)throw Error('Blob integrity');
  }else if(mode==='parallel-blobs'){
   let next=0;
   await Promise.all(Array.from({length:Math.min(count,parallelism)},async()=>{
    while(next<count){
     const digest=digests[next++];
     if(await sha256(await read('/blob/'+digest))!==digest)throw Error('Blob integrity');
    }
   }));
  }else{
   const decoded=await decodePack(await read('/pack/'+packDigest),packDigest);
   if(decoded.size!==count||digests.some(d=>!decoded.has(d)))throw Error('Pack membership');
  }
  return {mode,requests,payloadBytes,elapsedMs:performance.now()-start};
 }
 try{
  for(let i=0;i<rounds;i++)for(const mode of Array.from({length:3},(_,j)=>['blobs','parallel-blobs','pack'][(i+j)%3]))samples.push(await run(mode));
  return {schema:1,environment:'loopback HTTP/1.1, sequential and bounded parallel requests, synthetic delay, SHA-256 verification; no OPFS or browser',count,bytes,latencyMs,rounds,parallelism,samples};
 }finally{server.closeAllConnections();await new Promise(resolve=>server.close(resolve));}
}
if(process.argv[1]&&path.resolve(process.argv[1])===fileURLToPath(import.meta.url)){
 console.log(JSON.stringify(await benchmarkHttp(),null,2));
}
