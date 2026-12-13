import http from 'node:http';
import { randomBytes } from 'node:crypto';
import { spawn } from 'node:child_process';
import { fileURLToPath } from 'node:url';
import path from 'node:path';

const project = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const port = 8031;
const host = '127.0.0.1:' + port;
const origin = 'http://' + host;
const token = randomBytes(32).toString('hex');
let task = { state: 'idle', log: '', exit: null };
let child = null;
function append(data) { task.log = (task.log + data.toString()).slice(-65536); }
function start() {
  task = { state: 'running', log: '', exit: null };
  child = spawn('powershell.exe', ['-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', 'scripts/prepare-chunks.ps1'], { cwd: project, windowsHide: true, shell: false });
  child.stdout.on('data', append);
  child.stderr.on('data', append);
  child.on('error', e => { append(e.message); task.state = 'failed'; });
  child.on('close', code => { task.exit = code; task.state = code === 0 ? 'done' : 'failed'; child = null; });
}
const page = `<!doctype html><html lang="ru"><meta charset="utf-8"><title>L2 Asset Compiler</title>
<style>body{background:#24272c;color:#e5eaf2;font:15px system-ui;max-width:900px;margin:32px auto;padding:16px}button{padding:10px;background:#345c83;color:white;border:1px solid #678;border-radius:4px}pre{background:#17191e;padding:16px;white-space:pre-wrap;overflow-wrap:anywhere;max-height:60vh;overflow:auto}</style>
<h1>L2 Asset Compiler</h1><p>Подготовка чанков терейна 17_22 и 17_23. Исходные высоты не изменяются.</p>
<button id="run">Подготовить чанки</button><p id="status"></p><pre id="log"></pre>
<script>
const token = '${token}';
const run = document.getElementById('run');
async function refresh(){
 try {
 const r=await fetch('/status',{headers:{'X-L2-Token':token},cache:'no-store'});
 if(!r.ok) throw Error(r.status);
 const t=await r.json();
 document.getElementById('status').textContent=({idle:'Готов',running:'Выполняется',done:'Завершено',failed:'Ошибка'})[t.state];
 document.getElementById('log').textContent=t.log;
 run.disabled=t.state==='running';
 } catch(e){run.disabled=true;document.getElementById('status').textContent='Нет связи с локальным сервисом';}
}
run.onclick=async()=>{run.disabled=true;try{await fetch('/prepare',{method:'POST',headers:{'X-L2-Token':token}});}finally{await refresh();}};
refresh();setInterval(refresh,750);
</script></html>`;
const server = http.createServer((req,res)=>{
 res.setHeader('Cache-Control','no-store');
 res.setHeader('X-Content-Type-Options','nosniff');
 res.setHeader('X-Frame-Options','DENY');
 res.setHeader('Content-Security-Policy',"default-src 'none'; script-src 'unsafe-inline'; style-src 'unsafe-inline'; connect-src 'self'; frame-ancestors 'none'; base-uri 'none'");
 if(req.headers.host!==host || (req.headers.origin && req.headers.origin!==origin) || req.headers['sec-fetch-site']==='cross-site' && req.url!=='/'){res.writeHead(403).end();return;}
 if(req.method==='GET' && req.url==='/'){res.writeHead(200,{'Content-Type':'text/html; charset=utf-8'}).end(page);return;}
 if(req.headers['x-l2-token']!==token){res.writeHead(403).end();return;}
 if(req.method==='GET' && req.url==='/status'){res.writeHead(200,{'Content-Type':'application/json'}).end(JSON.stringify(task));return;}
 if(req.method==='POST' && req.url==='/prepare' && req.headers.origin===origin){
   if(child){res.writeHead(409).end();return;}
   start();res.writeHead(202).end();return;
 }
 res.writeHead(404).end();
});
server.listen(port,'127.0.0.1',()=>console.log('[L2 Asset Compiler] '+origin));
