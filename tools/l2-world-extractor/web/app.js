import {icon,packageView,terrainView} from './views/studio.js';
import {textureView} from './views/textures.js';
import {importantLog} from '../log-summary.mjs';
const $=id=>document.getElementById(id),token=document.querySelector('meta[name=token]').content;async function api(url,data,signal){const r=await fetch(url,{signal,method:data?'POST':'GET',headers:{'x-token':token,'Content-Type':'application/json'},body:data?JSON.stringify(data):undefined});const j=await r.json();if(!r.ok)throw Error(j.error||r.status);return j}function show(x){
 $('bspInstall').disabled=!(x?.kind==='bsp'&&x.state==='done'&&x.packageDir&&!x.installed);
 if(x?.kind==='bsp'){
  $('bspSummary').textContent=[x.state==='done'&&x.diagnosticOnly?'Диагностические чанки готовы к локальной проверке (НЕ production)':x.state,x.phase,x.compileExit===undefined?null:'compiler exit '+x.compileExit,x.strictCompilePass===false?'Строгая компиляция не пройдена':'',x.error].filter(Boolean).join(' · ');
  return;
 }
 $('extractSummary').textContent=typeof x==='string'?x:
  x?.state==='done'?'Завершено за '+((x.elapsedMs??0)/1000).toFixed(1)+' сек.; отчёт и события — в общем журнале.':
  [x?.state,x?.phase,x?.error].filter(Boolean).join(' · ')||'Ожидание';
}
// One shared, bounded log console for the whole Studio session.
let logCursor=0,visibleLog='';
function appendActivity(message){
 const box=$('activityLog'),nearBottom=box.scrollHeight-box.scrollTop-box.clientHeight<48;
 visibleLog=(visibleLog+String(message)).slice(-220000);
 box.textContent=visibleLog||'Журнал очищен. Новые события появятся здесь.';
 if(nearBottom)box.scrollTop=box.scrollHeight;
}
function localActivity(message){appendActivity('[Studio] '+message+'\n');}
$('activityToggle').onclick=()=>{
 const panel=$('activityPanel');
 panel.classList.toggle('collapsed');
 $('activityToggle').textContent=panel.classList.contains('collapsed')?'Развернуть':'Свернуть';
};
$('activityClear').onclick=()=>{visibleLog='';$('activityLog').textContent='Журнал очищен. Новые события появятся здесь.';};
$('activityCopy').onclick=async()=>{try{await navigator.clipboard.writeText(visibleLog);$('activityStatus').textContent='Журнал скопирован';}catch(e){localActivity('Не удалось скопировать: '+e.message);}};
$('activityCopyImportant').onclick=async()=>{try{await navigator.clipboard.writeText(importantLog(visibleLog));$('activityStatus').textContent='Скопирован краткий итог';}catch(e){localActivity('Не удалось скопировать итог: '+e.message);}};
async function pollActivity(){
 try{
  const page=await api('/logs?after='+logCursor);
  if(page.truncated)appendActivity('\n[Studio] Старые события удалены из памяти сервера (достигнут лимит).\n');
  for(const entry of page.entries){
   const stamp=new Date(entry.at).toLocaleTimeString('ru-RU');
   appendActivity('\n['+stamp+']['+entry.source+']['+(entry.phase||'status')+'] '+entry.text);
   logCursor=entry.id;
  }
  $('activityStatus').textContent='Событий: '+page.lastId+' · журнал ограничен 240 КБ';
 }catch(e){$('activityStatus').textContent='Журнал недоступен: '+e.message;}
 setTimeout(pollActivity,1200);
}
pollActivity();
const checks=[...document.querySelectorAll('section[data-view="World Maps"] input[type=checkbox]')];let preferredMap='',preferredMaps=[],ready=false,queue=Promise.resolve();
function snapshot(){return {textureProfile:$('textureProfile').value,textureScope:$('textureScope').value,texturePolicy:$('texturePolicy').value,client:$('client').value,output:$('output').value,map:$('map').value||preferredMap,maps:[...$('map').selectedOptions].map(x=>x.value),modes:checks.filter(x=>x.checked).map(x=>x.value)}}
function persist(){if(!ready)return Promise.resolve();const data=snapshot();$('settingsStatus').textContent='Сохранение…';queue=queue.catch(()=>{}).then(()=>api('/settings',data)).then(()=>{$('settingsStatus').textContent='Настройки сохранены';},e=>{$('settingsStatus').textContent='Ошибка сохранения: '+e.message;});return queue;}
async function scan(){const client=$('client').value;const a=await api('/scan',{client});if(client!==$('client').value)return;$('map').replaceChildren(...a.map(x=>new Option(x,x)));for(const o of $('map').options)o.selected=(preferredMaps.length?preferredMaps:[preferredMap]).includes(o.value);if(!$('map').selectedOptions.length&&a.length)$('map').selectedIndex=0;preferredMap=$('map').value;show('Найдено карт: '+a.length);}
$('scan').onclick=async()=>{try{await scan();await persist()}catch(e){localActivity('Ошибка экспорта: '+e.message);show(e.message)}};
$('map').onchange=()=>{preferredMap=$('map').value;preferredMaps=[...$('map').selectedOptions].map(x=>x.value);persist()};for(const k of ['client','output'])$(k).onchange=()=>{if(k==='client'){$('map').replaceChildren();preferredMap='';preferredMaps=[]}persist()};for(const c of checks)c.onchange=persist;for(const k of ['textureScope','texturePolicy','textureProfile'])$(k).onchange=persist;
async function init(){for(const el of [$('client'),$('output'),$('map'),$('scan'),$('run'),...checks])el.disabled=true;try{let s=await api('/settings');if(!s){s={client:localStorage.getItem('client')||'',output:localStorage.getItem('output')||'',map:'',modes:checks.map(x=>x.value)}}$('client').value=s.client;$('output').value=s.output;preferredMap=s.map;preferredMaps=s.maps||[];for(const c of checks)c.checked=s.modes.includes(c.value);$('textureProfile').value=s.textureProfile||'standard';$('textureScope').value=s.textureScope||'region';$('texturePolicy').value=s.texturePolicy||'incremental';ready=true;if(s.client)try{await scan();await persist()}catch(e){show('Не удалось найти карты: '+e.message)}else await persist();}catch(e){$('settingsStatus').textContent='Ошибка загрузки: '+e.message}finally{for(const el of [$('client'),$('output'),$('map'),$('scan'),$('run'),...checks])el.disabled=false;}}init().then(()=>{dashboard()});api("/performance").then(p=>$("perf").textContent=`${p.workers} рабочих потоков · бюджет ${p.memoryBudgetGB} ГБ`).catch(()=>{});
$('run').onclick=async()=>{try{if(!$('map').value||!$('output').value)throw Error('Выберите карту и папку экспорта');await persist();await api('/run',{textureProfile:$('textureProfile').value,textureScope:$('textureScope').value,texturePolicy:$('texturePolicy').value,client:$('client').value,map:$('map').value,maps:[...$('map').selectedOptions].map(x=>x.value),output:$('output').value,modes:checks.filter(x=>x.checked).map(x=>x.value)});$('run').disabled=true;const timer=setInterval(async()=>{try{const j=await api('/status');show(j);if(j.state!=='running'){clearInterval(timer);$('run').disabled=false;if(currentView==='Textures')refreshTextures()}}catch(e){clearInterval(timer);$('run').disabled=false;show(e.message)}},700)}catch(e){show(e.message)}};
const sections=['Dashboard','Packages','World Maps','Terrain','Textures','Static Meshes','Vegetation','Materials','Animations','Asset Compiler','Diagnostics','Settings','BSP'];
const glyphs=['▦','▤','▧','△','▣','◇','♧','◉','♙','⬡','▥','⚙'];
let currentView='',diagAbort;function navigate(name){currentView=name;diagAbort?.abort();for(const p of document.querySelectorAll('[data-view]'))p.hidden=p.dataset.view!==name;for(const b of document.querySelectorAll('nav button'))b.classList.toggle('active',b.dataset.name===name);$('heading').textContent=name;if(name==='Textures')refreshTextures();if(name==='Packages')packageView($('packages'),api);if(name==='Terrain')terrainView($('terrain'),api,token);if(name==='Dashboard')dashboard();if(name==='Diagnostics')diagnostics();}
for(const [i,name] of sections.entries()){const b=document.createElement('button');b.append(icon(i===12?9:i),document.createTextNode(name));b.dataset.name=name;b.onclick=()=>navigate(name);$('nav').append(b);if(!document.querySelector(`[data-view="${name}"]`)){const p=document.createElement('section');p.dataset.view=name;p.textContent='Раздел в разработке. Экспорт доступен в World Maps.';$('workspace').append(p);}}
let revision=0;async function refreshTextures(){const rev=++revision;try{const rows=await api('/textures');if(rev!==revision)return;$('textureCount').textContent=rows.filter(x=>x.preview&&!x.error).length;textureView($('gallery'),rows,token);}catch(e){$('gallery').textContent=e.message;}}
$('refresh').onclick=refreshTextures;navigate('Dashboard');
let lastState;async function monitor(){try{const j=await api('/status');if(j){$('jobState').textContent=j.state;if(j.state!==lastState||j.state==='running'){show(j);if(currentView==='Diagnostics'&&j.state==='done'&&lastState!==j.state)diagnostics();if(j.state==='done'&&currentView==='Dashboard')dashboard();lastState=j.state;}$('run').disabled=j.state==='running';$('bspRun').disabled=j.state==='running';}}catch(e){$('jobState').textContent='Offline';}setTimeout(monitor,1500)}monitor();

async function dashboard(){try{const summary=await api('/summary');$('textureCount').textContent=summary.success;const rows=await api('/packages');$('packageCount').textContent=rows.length;$('mapCount').textContent=rows.filter(x=>x.type==='UNR').length;$('paths').textContent=$('client').value+'\n'+$('output').value;}catch(e){$('packageCount').textContent='—';}}
async function sampleMetrics(){try{const m=await api('/metrics');$('metrics').textContent=`RSS экспортёра: ${(m.rss/1073741824).toFixed(2)} ГБ · CPU: ${m.cpuCorePercent.toFixed(0)}% одного логического CPU · свободно RAM: ${(m.freeRam/1073741824).toFixed(1)} ГБ`;}catch{}setTimeout(sampleMetrics,2000)}sampleMetrics();

let offset=0,diagTimer;async function diagnostics(){diagAbort?.abort();const ctrl=new AbortController();diagAbort=ctrl;try{const p=await api('/diagnostics?'+new URLSearchParams({q:$('errorSearch').value,type:$('errorType').value,offset}),undefined,ctrl.signal);if(ctrl.signal.aborted||currentView!=='Diagnostics')return;const selected=$('errorType').value;$('errorType').replaceChildren(new Option('Все ошибки',''),...p.types.map(([t,n])=>new Option(t+' ('+n+')',t)));$('errorType').value=selected;$('errorSummary').textContent=p.reports.map(r=>`${r.map}: ${r.success??0} / ${r.total??0} · ошибок ${r.failed??0}`).join('\n');$('errorPage').textContent=`${p.total?offset+1:0}–${Math.min(offset+50,p.total)} / ${p.total}`;$('errorPrev').disabled=offset===0;$('errorNext').disabled=offset+50>=p.total;$('errorRows').replaceChildren(...p.rows.map(e=>{const tr=document.createElement('tr');for(const v of [e.package,e.ref,e.error]){const td=document.createElement('td');td.textContent=v;tr.append(td)}return tr}));}catch(e){if(!ctrl.signal.aborted)$('errorPage').textContent=e.message;}}
$('errorSearch').oninput=()=>{clearTimeout(diagTimer);offset=0;diagTimer=setTimeout(()=>{if(currentView==='Diagnostics')diagnostics()},200)};$('errorType').onchange=()=>{offset=0;diagnostics()};$('errorPrev').onclick=()=>{offset=Math.max(0,offset-50);diagnostics()};$('errorNext').onclick=()=>{offset+=50;diagnostics()};

function configureBspMode(){const auto=$('bspAuto').checked;$('bspCsgPolicy').disabled=!auto;$('bspBundle').placeholder=auto?'Новая папка (по умолчанию: Output.bundle)':'Существующий bundle';}
$('bspAuto').onchange=configureBspMode;configureBspMode();
$('bspRun').onclick=async()=>{try{
 const auto=$('bspAuto').checked;
 if(!$('bspOutput').value.trim())throw Error('Укажите новую папку вывода BSP');
 if(auto&&(!$('client').value.trim()||$('map').selectedOptions.length!==1))throw Error('Выберите ровно одну карту в World Maps');
 if(!auto&&!$('bspBundle').value.trim())throw Error('Укажите существующий BSP bundle');
 $('bspRun').disabled=true;
 show(await api('/bsp/run',{mode:'experimental',auto,client:$('client').value,map:$('map').value,bundle:$('bspBundle').value,output:$('bspOutput').value,policyFile:$('bspCsgPolicy').value,reviewedCap:$('bspCap').value,surfacePolicy:$('bspPolicy').value}));
 }catch(e){localActivity('Ошибка BSP: '+e.message);$('bspSummary').textContent=e.message;$('bspRun').disabled=false;}};

$('bspInstall').onclick=async()=>{if(!confirm('Установить диагностические чанки в клиент? Предыдущий каталог будет сохранён в резервной копии.'))return;try{$('bspInstall').disabled=true;show(await api('/bsp/install',{confirm:true}));}catch(e){localActivity('Ошибка установки BSP: '+e.message);$('bspSummary').textContent=e.message;}};
