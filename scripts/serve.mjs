import https from 'node:https';
import http from 'node:http';
import {locateStatic,resolveStatic} from './static-security.mjs';
import fs from 'node:fs';
import path from 'node:path';
import { createGzip, createBrotliCompress, constants } from 'node:zlib';
import { pipeline } from 'node:stream/promises';
import { createHash, randomUUID } from 'node:crypto';
import os from 'node:os';
import { fileURLToPath } from 'node:url';

process.title = 'l2-bevy-server';

const project = process.argv.includes('--editor-worker') ? process.cwd() : path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const root = path.join(project, 'web');
const assets = path.join(project, 'assets');
const port = Number(process.env.VITE_DEV_PORT || process.env.PORT || 8030);
if(process.argv.includes('--local-bsp'))throw Error("Use .local/editor-tools/l2-editor-server.exe");
const local = process.argv.includes('--editor-worker');
const preview=process.argv.includes('--local-release');
if(preview&&local)throw Error('Choose one client mode');
if(local&&["registry.json","world/regions/17_22/bsp","material-editor","meshes"].some(n=>fs.existsSync(path.join(project,"content",n))))
  throw Error("Старая структура Content. Закройте редактор и выполните node scripts/migrate-content.mjs");
const loopback=local||preview;
const releasePolicy=preview&&await import('./production-policy.mjs');
const distribution=path.join(project,'target','release-preview','distribution');
const lights=local && (await import('./light-store.mjs')).lightStore(project,process.env.L2_BSP_PROJECT_DIR);
const bsp = local && (await import('./bsp-project.mjs')).localBsp(project,port,process.env.L2_BSP_PROJECT_DIR);
let staticInventory;
const custom=local && (await import("./material-store.mjs"));
const workerKey=local&&randomUUID();
const compiler=local && (await import('./asset-tools.mjs')).assetCompiler(project,()=>{staticInventory=undefined;});
const bindHost = loopback ? '127.0.0.1' : '0.0.0.0';
const publicHost = process.env.VITE_PUBLIC_HOST || 'fuzzy-app.ru';
const sslDir = process.env.VITE_SSL_DIR || 'C:/Users/chipe/Desktop/SSL-SERT/ssl-fuzzy-app';

const types = {
  '.html': 'text/html; charset=utf-8',
  '.js': 'text/javascript; charset=utf-8',
  '.mjs': 'text/javascript; charset=utf-8',
  '.wasm': 'application/wasm',
  '.json': 'application/json; charset=utf-8',
  '.css': 'text/css; charset=utf-8',
  '.bin': 'application/octet-stream',
  '.png': 'image/png',
  '.svg': 'image/svg+xml',
  '.ktx2': 'application/octet-stream',
};

function readCert(name) {
  const file = path.join(sslDir, name);
  if (!fs.existsSync(file)) {
    console.error(`[l2-bevy] нет сертификата ${file}`);
    process.exit(1);
  }
  return fs.readFileSync(file);
}

/** Как у l2-client: COOP/COEP на случай SharedArrayBuffer / workers. */
const isolationHeaders = {
  'X-Content-Type-Options': 'nosniff',
  'X-Frame-Options': 'DENY',
  'Content-Security-Policy-Report-Only': "default-src 'self'; script-src 'self' 'wasm-unsafe-eval'; style-src 'self' 'unsafe-inline'; img-src 'self' data: blob:; worker-src 'self' blob:; connect-src 'self'; object-src 'none'; base-uri 'none'; frame-ancestors 'none'",
  'Referrer-Policy': 'no-referrer',
  'Strict-Transport-Security': 'max-age=86400',
  'Cross-Origin-Opener-Policy': 'same-origin',
  'Cross-Origin-Embedder-Policy': 'require-corp',
  'Cross-Origin-Resource-Policy': 'same-origin',
};

// Cache only in this server process; a restart or changed source invalidates it.
const compressed = new Map();
const cacheDir = fs.mkdtempSync(path.join(os.tmpdir(), 'l2-wasm-'));
process.on('exit', () => { try { fs.rmSync(cacheDir, { recursive: true, force: true }); } catch {} });
function accepted(header, name) {
  return String(header || '').split(',').some(part => {
    const [encoding, ...params] = part.trim().toLowerCase().split(';');
    const q = params.map(p => p.trim()).find(p => p.startsWith('q='));
    return encoding === name && (!q || Number(q.slice(2)) > 0);
  });
}
async function packed(file, stat, encoding) {
  const key = JSON.stringify([file, stat.size, stat.mtimeMs, stat.ctimeMs, encoding]);
  if (!compressed.has(key)) {
    const dest = path.join(cacheDir, createHash('sha256').update(key).digest('hex'));
    const job = (async () => {
      const codec = encoding === 'br'
        ? createBrotliCompress({ params: { [constants.BROTLI_PARAM_QUALITY]: 4 } })
        : createGzip({ level: 1 });
      await pipeline(fs.createReadStream(file), codec, fs.createWriteStream(dest));
      const after = await fs.promises.stat(file);
      if (after.size !== stat.size || after.mtimeMs !== stat.mtimeMs || after.ctimeMs !== stat.ctimeMs) throw Error('WASM changed during compression');
      return { file: dest, size: (await fs.promises.stat(dest)).size };
    })();
    compressed.set(key, job);
    job.catch(() => { compressed.delete(key); fs.rm(dest, { force: true }, () => {}); });
  }
  return compressed.get(key);
}
async function send(req, res) {
  if(local && req.headers["x-l2-worker"]!==workerKey){res.writeHead(403);res.end();return;}
  if (loopback && (req.headers.host !== `127.0.0.1:${port}` || req.headers['sec-fetch-site'] === 'cross-site')) {
    res.writeHead(403);
    res.end();
    return;
  }
  for(const [name,value] of Object.entries(isolationHeaders)) res.setHeader(name,value);
  if(local&&(req.url==="/bsp-local/lights"||req.url==="/assets/world/environment/lights.l2e"))
    return lights.serve(req,res,port);
  if(local&&req.method==="GET"&&(req.url.startsWith("/bsp-local/terrain")||
      /^\/assets\/(?:textures\/terrain\/diffuse\.ktx2|world\/regions\/17_2[23]\/terrain\/layers\.l2t)$/.test(req.url))){
    try{
      const url=new URL(req.url,"http://127.0.0.1");
      const bytes=url.pathname==="/bsp-local/terrain"?
        custom.liveTerrain(project,url.searchParams.get("slot"),Number(url.searchParams.get("draft"))):
        custom.terrainAssets(project)?.get(url.pathname.slice(8));
      if(bytes){
        res.writeHead(200,{"Content-Type":"application/octet-stream","Cache-Control":"no-store"});
        res.end(bytes);return;
      }
    }catch(err){
      console.warn("Terrain",err.message);
      res.writeHead(422,{"Cache-Control":"no-store"});res.end(err.code?"Content":err.message);return;
    }
  }
  const material=local&&/^\/assets\/textures\/([0-9a-f]{64})\.ktx2$/.exec(req.url);
  if(material){
    try{
      const bytes=custom.overrideImage(project,material[1])??custom.sceneImage(project,material[1])??compiler.texture(material[1]);
      if(bytes){res.writeHead(200,{"Content-Type":"image/ktx2","Cache-Control":"no-store"});res.end(bytes);return;}
    }catch{res.writeHead(500);res.end();return;}
  }
  if (compiler && req.url.startsWith('/asset-compiler/'))return compiler(req,res);
  if (bsp && (req.url==='/bsp-project' || req.url.startsWith('/bsp-local/') || req.url.startsWith('/assets/bsp-local/')))
    return bsp(req,res);
  if (!['GET','HEAD'].includes(req.method)) {res.writeHead(405,{'Allow':'GET, HEAD'});res.end();return;}
  if (local && req.url==='/static-mesh/inventory') {
    try {
      const {loadInventory,inspectorData}=await import('../tools/l2-world-extractor/static-mesh.mjs');
      const source=compiler.activeRoot();
      if(!staticInventory||staticInventory.source!==source){
        const data=inspectorData(loadInventory(project,null,source));
        staticInventory={source,bytes:Buffer.from(JSON.stringify(data))};
      }
      res.writeHead(200,{'Content-Type':'application/json; charset=utf-8','Content-Length':staticInventory.bytes.length,'Cache-Control':'no-store'});
      res.end(req.method==='HEAD'?undefined:staticInventory.bytes);
    } catch(err) {
      console.warn('[static-mesh]',err.message);
      res.writeHead(422);
      res.end();
    }
    return;
  }
  if ((req.url||'').length>8192) {res.writeHead(414);res.end();return;}
  if (req.method === 'GET' && (req.url === '/favicon.ico' || req.url === '/favicon.png')) {
    res.writeHead(204);
    res.end();
    return;
  }
  const pathname=req.url.split('?')[0];
  if(loopback&&pathname==='/release-trust.mjs'){
    res.writeHead(200,{'Content-Type':'text/javascript','Cache-Control':'no-store'});
    res.end("export const releaseTrustKey=null,productionMode=false,localMode='"+(local?'editor':'release')+"';");
    return;
  }
  let file;
  if(preview){
    const name=releasePolicy.productionPath(req.url);
    const prefix='assets/distribution/';
    if(name&&releasePolicy.productionBootstrapFiles.includes(name)){
      file={base:root,file:path.join(root,name)};
    }else if(pathname==='/assets/distribution/release.json'){
      file={base:distribution,file:path.join(distribution,'release.json')};
    }else if(name&&(name.startsWith(prefix+'blobs/')||name.startsWith(prefix+'releases/'))){
      file={base:distribution,file:path.join(distribution,name.slice(prefix.length))};
    }else{res.writeHead(404);res.end();return;}
  }else try {file=locateStatic(req.url || '/',root,assets);} catch {res.writeHead(400);res.end();return;}
  if (!file) {
    res.writeHead(403);
    res.end();
    return;
  }
  try {
    file=await resolveStatic(file);
    if(!file){res.writeHead(403);res.end();return;}
  } catch {res.writeHead(404);res.end();return;}
  fs.stat(file, async (err, stat) => {
    if (err || !stat.isFile()) {
      res.writeHead(404);
      res.end(req.method === 'HEAD' ? undefined : 'not found');
      return;
    }
    const type = types[path.extname(file).toLowerCase()] || 'application/octet-stream';
    const wasm = path.extname(file) === '.wasm';
    const header = req.headers['accept-encoding'];
    let encoding = wasm && accepted(header, 'br') ? 'br' : wasm && accepted(header, 'gzip') ? 'gzip' : null;
    let payload = { file, size: stat.size };
    if (encoding) {
      try { payload = await packed(file, stat, encoding); }
      catch (e) { console.warn('[l2-bevy] compression fallback:', e.message); encoding = null; }
    }
    if (res.destroyed) return;
    res.writeHead(200, {
      'Content-Type': type,
      'Content-Length': payload.size,
      ...(encoding ? {'Content-Encoding': encoding} : {}),
      ...(wasm ? {'Vary': 'Accept-Encoding'} : {}),
      'Cache-Control': 'no-cache',
      ...isolationHeaders,
    });
    if (req.method === 'HEAD') { res.end(); return; }
    const stream = fs.createReadStream(payload.file);
    stream.on('error', () => res.destroy());
    res.on('close', () => stream.destroy());
    stream.pipe(res);
  });
}

const server = loopback ? http.createServer(send) : https.createServer(
  {
    key: readCert('certificate.key'),
    cert: readCert('certificate.crt'),
    ca: readCert('certificate_ca.crt'),
  },
  send,
);

server.on('error', (err) => {
  console.error(`[l2-bevy] ${err.message}`);
  process.exit(1);
});

fs.mkdirSync(assets, { recursive: true });

async function warmWasm() {
  const file = path.join(root, 'pkg', 'l2_bevy_bg.wasm');
  try {
    const stat = await fs.promises.stat(file);
    const started = Date.now();
    const br = await packed(file, stat, 'br');
    const gzip = await packed(file, stat, 'gzip');
    console.log('[l2-bevy] WASM compression: original=' + stat.size + ' br=' + br.size + ' gzip=' + gzip.size + ' (' + (Date.now()-started) + ' ms)');
  } catch (e) { console.warn('[l2-bevy] WASM warmup skipped:', e.message); }
}
if (!loopback) await warmWasm();
if(local){
  // Only Rust listens on TCP. Closing its stdin pipe also stops the worker
  // when IDEA forcibly terminates the server.
  process.stdin.once("end",()=>process.exit(0));
  process.stdin.resume();
  const pipe=String.raw`\\.\pipe\l2-editor-`+randomUUID();
  server.listen(pipe,()=>console.log(pipe+" "+workerKey));
}else server.listen(port, bindHost, () => {
  console.log(loopback ? `[l2-bevy] http://127.0.0.1:${port}/` : `[l2-bevy] https://${publicHost}/`);
  console.log(`[l2-bevy] listen ${bindHost}:${port}`);
  console.log(`[l2-bevy] page ${root}`);
  console.log(`[l2-bevy] assets ${assets}`);
});
