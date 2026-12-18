// Local only. Serve a fixed set of diagnostic assets to a disposable browser profile.
import {createServer} from 'node:http';
import {spawn} from 'node:child_process';
import {randomUUID} from 'node:crypto';
import {mkdirSync,readFileSync,writeFileSync} from 'node:fs';
import {join,resolve} from 'node:path';
import {buildScene,compareFrames} from './l2-world-extractor/legacy/bsp-v218.mjs';

const [pkg,preview,out,...extra] = process.argv.slice(2);
if (!out || extra.length) throw Error('Expected wasm-bindgen folder, replay preview, new private output folder');
const {routes,frames,triangles,zones,solid} = buildScene(preview);
const files = new Map([
  ['bsp_visibility.js',['text/javascript',readFileSync(join(pkg,'bsp_visibility.js'))]],
  ['bsp_visibility_bg.wasm',['application/wasm',readFileSync(join(pkg,'bsp_visibility_bg.wasm'))]],
  ['assets/shaders/bsp_split.wgsl',['text/plain',readFileSync('assets/shaders/bsp_split.wgsl')]],
  ['zones',['application/octet-stream',Buffer.from(zones.buffer)]],
  ['solid',['application/octet-stream',solid]],
]);
mkdirSync(out);
const base = '/'+randomUUID()+'/';
const html = `<!doctype html><canvas id="scene" width="512" height="384"></canvas><script type="module">
const log = msg=>fetch('log',{method:'POST',body:String(msg)});
window.onerror = (m,u,l,c,e)=>log(m+' '+e?.stack);
window.onunhandledrejection = e=>log(e.reason?.stack || e.reason);
console.error = (...a)=>log(a.join(' '));
const shots = ${JSON.stringify(frames.map(f=>f.values))};
const load = async name=>(await fetch(name)).arrayBuffer();
const zones = new Float32Array(await load('zones')), solid = new Uint8Array(await load('solid'));
window.v218_zones = ()=>zones;
window.v218_solid = ()=>solid;
window.v218_camera = i=>new Float32Array(shots[i]??[]);
window.v218_frame = (i,data)=>{
  if (data.length!==512*384*4) throw Error('Unexpected screen resolution '+data.length);
  const canvas=document.createElement('canvas');
  canvas.width=512; canvas.height=384;
  canvas.getContext('2d').putImageData(new ImageData(new Uint8ClampedArray(data),512,384),0,0);
  const png = canvas.toDataURL().split(',')[1];
  fetch('frame/'+i,{method:'POST',body:new Blob([data,png])});
};
if(!navigator.gpu) throw Error('WebGPU unavailable');
const adapter=await navigator.gpu.requestAdapter();
await log('WebGPU '+JSON.stringify([adapter?.info.vendor,adapter?.info.architecture,adapter?.info.description]));
const {default:init}=await import('./bsp_visibility.js');
await init();
</script>`;
let browser,done=false;
const shots = new Map();
function finish(err) {
  if (done) return;
  done=true;
  if (err) {console.error(err);process.exitCode=1;}
  clearTimeout(timer);
  browser?.kill();
  server.close();
  server.closeAllConnections();
}
const timer = setTimeout(()=>finish(Error('No complete frame set, received '+shots.size)),150000);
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
    const i=Number(/^frame\/(\d+)$/.exec(name)?.[1]);
    const n=512*384*4;
    if (!frames[i] || shots.has(i) || size<=n) throw Error('Unexpected frame '+name);
    shots.set(i,payload.subarray(0,n));
    writeFileSync(join(out,i+'-'+frames[i].name+'.png'),Buffer.from(payload.toString('ascii',n),'base64'),{flag:'wx'});
    if (shots.size===frames.length) {
      const comparisons=compareFrames(frames,shots);
      writeFileSync(join(out,'report.json'),JSON.stringify({routes,triangles,comparisons},null,2),{flag:'wx'});
      console.table(comparisons);
      finish();
    }
  } catch(err) {finish(err);}
});
server.listen(0,'127.0.0.1',()=>{
  browser=spawn(process.env.CHROME_PATH??'C:/Program Files/Google/Chrome/Application/chrome.exe',
    ['--headless','--disable-background-networking','--force-device-scale-factor=1',
      '--user-data-dir='+resolve(out,'profile'),'http://127.0.0.1:'+server.address().port+base],
    {windowsHide:true,stdio:'ignore'});
  browser.once('error',finish);
  browser.once('exit',code=>{if (!done) finish(Error('Browser stopped '+code));});
});
