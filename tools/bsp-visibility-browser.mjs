// Local only. Serve a fixed set of diagnostic assets to a disposable browser profile.
import {createServer} from 'node:http';
import {spawn} from 'node:child_process';
import {createHash,randomUUID} from 'node:crypto';
import {mkdirSync,readFileSync,writeFileSync} from 'node:fs';
import {join,resolve} from 'node:path';
import {buildScene,compareFrames} from './l2-world-extractor/legacy/bsp-visibility.mjs';
import {benchmarkFrames,frameOptions,summarizeRun} from './diagnostic-client.mjs';

const [pkg,preview,out,...extra] = process.argv.slice(2);
if (!out) throw Error('Expected wasm-bindgen folder, replay preview, new output folder');
const {bench,serve,durationMs,samples:sampleCount}=frameOptions(extra);
const {routes,frames:views,triangles,zones,solid} = buildScene(preview);
const frames=bench?benchmarkFrames(views):views;
const files = new Map([
  ['bsp_visibility.js',['text/javascript',readFileSync(join(pkg,'bsp_visibility.js'))]],
  ['bsp_visibility_bg.wasm',['application/wasm',readFileSync(join(pkg,'bsp_visibility_bg.wasm'))]],
  ['assets/shaders/bsp_split.wgsl',['text/plain',readFileSync('assets/shaders/bsp_split.wgsl')]],
  ['zones',['application/octet-stream',Buffer.from(zones.buffer)]],
  ['solid',['application/octet-stream',solid]],
]);
mkdirSync(out);
const base = '/'+randomUUID()+'/';
const html = `<!doctype html><meta name="viewport" content="width=device-width,initial-scale=1">
<canvas id="scene" width="512" height="384"></canvas><p id="status">Loading WebGPU…</p><script type="module">
const status=document.querySelector('#status');
const log = msg=>fetch('log',{method:'POST',body:String(msg)});
window.onerror = (m,u,l,c,e)=>log(m+' '+e?.stack);
window.onunhandledrejection = e=>log(e.reason?.stack || e.reason);
console.error = (...a)=>log(a.join(' '));
const shots = ${JSON.stringify(frames.map(f=>f.values))};
const load = async name=>(await fetch(name)).arrayBuffer();
const zones = new Float32Array(await load('zones')), solid = new Uint8Array(await load('solid'));
window.v218_zones = ()=>zones;
window.v218_solid = ()=>solid;
const samples=${bench?sampleCount:0},durationMs=${durationMs};
const ticks=new Float64Array(samples+1);
let wasm,device,cursor=0,interrupted=false,started,finished=false;
document.addEventListener('visibilitychange',()=>{interrupted=true;});
window.v219_device=(name,backend,features,limits)=>{device={name,backend,features,limits};};
window.v219_samples=()=>samples;
window.v219_tick=()=>{
  ticks[cursor++]=performance.now();
  if(document.hidden) interrupted=true;
};
window.v218_camera = i=>{
  cursor=0;
  started??=performance.now();
  status.textContent=finished?'Capture complete':'WebGPU '+(i+1)+' ('+Math.floor((performance.now()-started)/1000)+' s)';
  return new Float32Array(finished?[]:shots[i%shots.length]);
};
window.v218_frame = (i,data)=>{
  if (data.length!==512*384*4) throw Error('Unexpected screen resolution '+data.length);
  const canvas=document.createElement('canvas');
  canvas.width=512; canvas.height=384;
  canvas.getContext('2d').putImageData(new ImageData(new Uint8ClampedArray(data),512,384),0,0);
  const png = canvas.toDataURL().split(',')[1];
  const elapsedMs=performance.now()-started;
  finished=(i+1)%shots.length===0 && elapsedMs>=durationMs;
  const meta={device,heapBytes:wasm?.memory?.buffer.byteLength,interrupted,elapsedMs,finished,
    ticks:Array.from(ticks.subarray(0,cursor)),agent:navigator.userAgent,
    dpr:devicePixelRatio,adapter:info};
  fetch('frame/'+i,{method:'POST',body:new Blob([data,png,'\\n',JSON.stringify(meta)])});
};
if(!navigator.gpu) throw Error(status.textContent='WebGPU unavailable');
const adapter=await navigator.gpu.requestAdapter();
if(!adapter) throw Error(status.textContent='WebGPU adapter unavailable');
const info={vendor:adapter.info?.vendor,architecture:adapter.info?.architecture,
  description:adapter.info?.description,features:[...adapter.features]};
await log('WebGPU '+JSON.stringify([info.vendor,info.architecture,info.description]));
const {default:init}=await import('./bsp_visibility.js');
wasm=await init();
</script>`;
let browser,done=false;
const shots = new Map(),telemetry=new Map();
let cycle=0;
const wasmSHA256=createHash('sha256').update(files.get('bsp_visibility_bg.wasm')[1]).digest('hex');
function finish(err) {
  if (done) return;
  done=true;
  if (err) {console.error(err);process.exitCode=1;}
  clearTimeout(timer);
  browser?.kill();
  server.close();
  server.closeAllConnections();
}
const timer = setTimeout(()=>finish(Error('No complete frame set, received '+shots.size)),
  durationMs+(serve?900000:bench?360000:150000));
const server = createServer(async(req,res)=>{
  if (!req.url.startsWith(base)) return res.writeHead(404).end();
  const name=req.url.slice(base.length);
  if (!name) return res.writeHead(200,{'Content-Type':'text/html'}).end(html);
  if (files.has(name)) {
    const [type,content]=files.get(name);
    return res.writeHead(200,{'Content-Type':type}).end(content);
  }
  if (req.method!=='POST') {console.log('Missing asset',name);return res.writeHead(404).end();}
  try {
    const chunks=[];
    let size=0;
    for await (const part of req) {
      size+=part.length;
      if (size>3000000) throw Error('Oversized frame');
      chunks.push(part);
    }
    const payload=Buffer.concat(chunks);
    res.end();
    if (name==='log') {console.log(payload.toString().slice(0,1200));return;}
    const seq=Number(/^frame\/(\d+)$/.exec(name)?.[1]);
    const i=seq-cycle*frames.length;
    const n=512*384*4;
    if (!frames[i] || shots.has(i) || size<=n) throw Error('Unexpected frame '+name);
    const end=payload.indexOf(10,n);
    if (end<0) throw Error('Missing metadata');
    const meta=JSON.parse(payload.toString('utf8',end+1));
    telemetry.set(i,meta);
    if (bench) writeFileSync(join(out,seq+'-timings.json'),JSON.stringify(meta),{flag:'wx'});
    shots.set(i,payload.subarray(0,n));
    if (!cycle || meta.finished) writeFileSync(join(out,seq+'-'+frames[i].name+'.png'),
      Buffer.from(payload.toString('ascii',n,end),'base64'),{flag:'wx'});
    if (shots.size===frames.length) {
      const comparisons=compareFrames(frames,shots);
      const timing=bench?summarizeRun(frames,shots,telemetry):undefined;
      const {device,agent,dpr,adapter}=telemetry.get(0);
      const {finished,elapsedMs}=telemetry.get(frames.length-1);
      const report={wasmSHA256,device,agent,dpr,adapter,routes,triangles,comparisons,timing,cycle,elapsedMs};
      if (durationMs) writeFileSync(join(out,'cycle-'+cycle+'.json'),JSON.stringify(report,null,2),{flag:'wx'});
      if (!finished) {
        if (!durationMs || elapsedMs>=durationMs) throw Error('Inconsistent cycle end');
        cycle++;
        shots.clear();
        telemetry.clear();
        console.log('Completed cycles',cycle);
        return;
      }
      if (!(elapsedMs>=durationMs)) throw Error('Short run');
      writeFileSync(join(out,'report.json'),JSON.stringify(report,null,2),{flag:'wx'});
      console.table(timing??comparisons);
      finish();
    }
  } catch(err) {finish(err);}
});
server.listen(0,'127.0.0.1',()=>{
  const url='http://127.0.0.1:'+server.address().port+base;
  if (serve) {console.log('Open over a private loopback tunnel',url);return;}
  browser=spawn(process.env.CHROME_PATH??'C:/Program Files/Google/Chrome/Application/chrome.exe',
    ['--disable-background-networking','--force-device-scale-factor=1',
      '--user-data-dir='+resolve(out,'profile'),url],
    {windowsHide:false,stdio:'ignore'});
  browser.once('error',finish);
  browser.once('exit',code=>{if (!done) finish(Error('Browser stopped '+code));});
});
