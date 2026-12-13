import {createTransferGate} from './launcher-transfer.mjs';
import {openAssetManager} from './asset-manager.mjs';
import {engineStorage,estimateEngine,installEngineFile} from './client-release.mjs';
export async function launchInstaller(release) {
  const panel=document.createElement('section');
  panel.className='l2-launcher';
  panel.innerHTML=`
    <style>
      .l2-launcher{position:fixed;inset:0;z-index:3000;overflow:auto;box-sizing:border-box;color:#e8e4da;font:14px/1.5 system-ui,sans-serif;background:radial-gradient(ellipse at 18% 25%,#37434a 0,transparent 48%),radial-gradient(ellipse at 80% 90%,#30271d 0,transparent 50%),#0b1017;display:flex;flex-direction:column;padding:clamp(20px,4vw,64px)}
      .l2-launcher *{box-sizing:border-box}
      .l2-launcher header,.l2-launcher footer{display:flex;justify-content:space-between;align-items:center;gap:16px;flex-wrap:wrap;color:#a6aeb8;font-size:12px;letter-spacing:.12em}
      .l2-launcher main{width:min(1120px,100%);margin:auto;display:grid;grid-template-columns:1fr minmax(0,440px);gap:clamp(24px,6vw,90px);align-items:center;padding:40px 0}
      .l2-launcher .hero{position:relative;padding:32px 0}
      .l2-launcher .eyebrow{color:#d2b37a;letter-spacing:.25em;font-size:11px;text-transform:uppercase}
      .l2-launcher h1{font:400 clamp(44px,7vw,100px)/.95 Georgia,serif;letter-spacing:-.045em;margin:24px 0 12px;color:#f1e5c8;text-shadow:0 4px 40px #d9b57433}
      .l2-launcher .subtitle{font:400 clamp(16px,2.4vw,28px) Georgia,serif;letter-spacing:.32em;color:#d2b37a}
      .l2-launcher .intro{max-width:360px;color:#a6aeb8;margin:30px 0}
      .l2-launcher .rule{height:1px;width:100px;background:linear-gradient(90deg,#d2b37a,transparent);margin:24px 0}
      .l2-launcher .install-card{background:#121923ee;border:1px solid #a68b573b;border-radius:16px;padding:clamp(20px,3vw,32px);box-shadow:0 24px 80px #0007}
      .l2-launcher h2{font-size:23px;margin:8px 0 20px;font-weight:600}
      .l2-launcher .state{display:flex;align-items:center;gap:8px;color:#d2b37a;font-size:12px}
      .l2-launcher .state:before{content:'';width:7px;height:7px;border-radius:50%;background:currentColor;box-shadow:0 0 12px currentColor}
      .l2-launcher .metrics{display:grid;grid-template-columns:repeat(3,minmax(0,1fr));gap:8px;margin:20px 0}
      .l2-launcher .metric{background:#0b111a;border:1px solid #ffffff0d;border-radius:8px;padding:10px;min-width:0}
      .l2-launcher .metric small{display:block;color:#a6aeb8;font-size:11px}
      .l2-launcher .metric strong{display:block;font-size:clamp(12px,1.5vw,16px);margin-top:5px;font-variant-numeric:tabular-nums}
      .l2-launcher label{display:block;color:#b9c1cb;font-size:12px;margin:14px 0}
      .l2-launcher label[hidden]{display:none}
      .l2-launcher progress{display:block;width:100%;height:5px;margin-top:8px;border:0;border-radius:8px;overflow:hidden;background:#29313d;appearance:none}
      .l2-launcher progress::-webkit-progress-bar{background:#29313d;border-radius:8px}
      .l2-launcher progress::-webkit-progress-value{background:linear-gradient(90deg,#96723f,#e3c58a);border-radius:8px}
      .l2-launcher progress::-moz-progress-bar{background:#d2b37a;border-radius:8px}
      .l2-launcher .total progress{height:9px}
      .l2-launcher .total-head{display:flex;justify-content:space-between;align-items:center}
      .l2-launcher [data-percent]{font-size:24px;color:#f1e5c8;font-variant-numeric:tabular-nums}
      .l2-launcher [data-status]{min-height:42px;overflow-wrap:anywhere;color:#dce1e7;font-size:13px}
      .l2-launcher [data-details],.l2-launcher [data-version]{font-size:11px;color:#a6aeb8;overflow-wrap:anywhere}
      .l2-launcher button{width:100%;min-height:54px;border:1px solid #e8c98d;border-radius:8px;background:linear-gradient(110deg,#b38a4e,#e5c98e);color:#17130d;font:700 15px system-ui;letter-spacing:.18em;text-transform:uppercase;cursor:pointer;margin-top:12px;box-shadow:0 6px 24px #d2b37a26}
      .l2-launcher button:disabled{background:#252d37;color:#89929e;border-color:#38414d;cursor:wait;box-shadow:none}
      .l2-launcher button:not(:disabled):hover{filter:brightness(1.12)}
      .l2-launcher button:focus-visible{outline:2px solid white;outline-offset:4px}
      .l2-launcher[data-state=ready] .state{color:#8ed5b0}
      .l2-launcher[data-state=error] .state,.l2-launcher[data-state=error] [data-status]{color:#ffaaa2}
      @media(max-width:760px){.l2-launcher main{grid-template-columns:1fr;gap:16px;padding:20px 0}.l2-launcher .hero{padding:8px 0}.l2-launcher .intro,.l2-launcher .rule{display:none}.l2-launcher h1{margin:12px 0}.l2-launcher footer{margin-top:20px}}
      .l2-launcher nav{display:flex;gap:8px;flex-wrap:wrap;margin-top:20px}
      .l2-launcher nav button,.l2-launcher [data-transfer],.l2-launcher [data-dismiss]{width:auto;min-height:40px;padding:8px 18px;background:#19212d;color:#e8e4da;box-shadow:none;font-size:12px;letter-spacing:.04em}
      .l2-launcher [data-drawer]{position:absolute;z-index:2;top:130px;left:20px;width:min(380px,calc(100% - 40px));padding:24px;background:#141c27;border:1px solid #a68b5777;box-shadow:0 20px 70px #000b;border-radius:12px}
      .l2-launcher [hidden]{display:none!important}
      .l2-launcher details{font-size:11px;color:#a6aeb8;margin-top:16px}
      .l2-launcher{padding:0;display:grid;grid-template-columns:104px minmax(0,1fr);grid-template-rows:auto 1fr auto;background:radial-gradient(ellipse at 70% 12%,#65706b55,transparent 55%),linear-gradient(135deg,#263945,#101923 60%,#171a20)}
      .l2-launcher header{grid-column:2;padding:22px 32px;border-bottom:1px solid #d2b37a33;background:#0b111aaa}
      .l2-launcher nav{grid-column:1;grid-row:1/4;display:flex;flex-direction:column;flex-wrap:nowrap;gap:4px;margin:0;padding:24px 8px;background:#0b111aee;border-right:1px solid #d2b37a33}
      .l2-launcher nav button{width:100%;padding:12px 4px;margin:0;border:0;border-radius:4px;background:transparent;letter-spacing:0;text-transform:none}
      .l2-launcher nav button[aria-current=true]{background:#d2b37a20;color:#e5c98e}
      .l2-launcher main{grid-column:2;width:100%;max-width:1280px;padding:32px;grid-template-columns:minmax(0,1fr);gap:20px;align-self:stretch}
      .l2-launcher .hero{min-height:300px;display:flex;flex-direction:column;justify-content:center;padding:40px;border:1px solid #d2b37a33;background:linear-gradient(90deg,#0b111aee,transparent),radial-gradient(ellipse at 80% 30%,#a28c6055,transparent 60%);border-radius:8px}
      .l2-launcher .install-card{padding:20px 24px;border-radius:8px;display:grid;grid-template-columns:minmax(0,1fr) minmax(160px,240px);gap:8px 24px;align-items:center}
      .l2-launcher .install-card h2{margin:0}
      .l2-launcher .install-card .total,.l2-launcher .install-card [data-status]{grid-column:1}
      .l2-launcher [data-play],.l2-launcher [data-transfer]{grid-column:2;grid-row:1/3;margin:0}
      .l2-launcher [data-transfer]{width:100%;min-height:54px;background:linear-gradient(110deg,#b38a4e,#e5c98e);color:#17130d;font-weight:700}
      .l2-launcher [data-transfer]:disabled{background:#252d37;color:#89929e}

      .l2-launcher .metrics,.l2-launcher .install-card label:not(.total),.l2-launcher .install-card details{display:none}
      .l2-launcher[data-page=downloads] .metrics{display:grid;grid-column:1/-1}
      .l2-launcher[data-page=downloads] .install-card label:not(.total),.l2-launcher[data-page=downloads] .install-card details{display:block;grid-column:1/-1}
      .l2-launcher[data-page=downloads] .hero{display:none}
      .l2-launcher [data-drawer]{position:fixed;top:0;bottom:0;left:104px;width:min(420px,calc(100% - 104px));border-radius:0;overflow:auto;padding:32px;z-index:5}
      .l2-launcher footer{grid-column:2;padding:16px 32px}
      .l2-launcher [data-status]{min-height:0;margin:0}
      .l2-launcher .hero{background:linear-gradient(90deg,#0b111aee 0%,#0b111a66 55%,transparent),url('/launcher-aden.svg') center right/cover no-repeat,#182631}
      .l2-launcher[data-page=downloads] main{align-content:start}
      .l2-launcher[data-state=ready] [data-transfer]{display:none}
      .l2-launcher [data-events] p{padding:12px 0;border-bottom:1px solid #ffffff18;color:#c5cbd3}
      .l2-launcher nav button:disabled,.l2-launcher [data-transfer]:disabled{opacity:.5;cursor:default}
      @media(max-width:760px){.l2-launcher{display:flex;padding:0}.l2-launcher nav{flex-direction:row;flex-wrap:wrap;padding:8px}.l2-launcher nav button{width:auto;flex:1}.l2-launcher main{padding:16px}.l2-launcher .hero{padding:24px;min-height:220px}.l2-launcher .install-card{display:block}.l2-launcher [data-play],.l2-launcher [data-transfer]{margin-top:12px}.l2-launcher [data-drawer]{left:0;width:100%;top:0}.l2-launcher footer{padding:16px}}
    </style>
    <header><span>LINEAGE II · SALVATION</span><span>Игровой центр</span></header><nav aria-label="Разделы"><button data-nav="home" aria-current="true">Главная</button><button data-nav="downloads">Загрузки</button><button data-nav="events">События</button><button data-nav="settings">Настройки</button><button data-nav="help">Помощь</button></nav><aside data-drawer hidden><h2 data-drawer-title></h2><p data-drawer-text></p><div data-events></div><button data-dismiss>Закрыть</button></aside>
    <main>
      <div class="hero"><div class="eyebrow">The world of Aden</div><h1>LINEAGE II</h1><div class="subtitle">SALVATION</div><div class="rule"></div><p class="intro">Возвращение в мир Аден. Подготовьте клиент к путешествию — необходимые ресурсы будут проверены и сохранены на этом устройстве.</p></div>
      <section class="install-card" aria-label="Установка клиента">
        <div class="state" data-phase>Подготовка</div><h2>Игровой клиент</h2>
        <div class="metrics"><div class="metric"><small>Размер</small><strong data-size>—</strong></div><div class="metric"><small>Найдено</small><strong data-found>—</strong></div><div class="metric"><small>Загрузить*</small><strong data-missing>—</strong></div></div>
        <label class="total"><span class="total-head">Общий прогресс <strong data-percent>0%</strong></span><progress data-total value="0" max="1"></progress></label>
        <label>Игровой контент<progress data-content value="0" max="1"></progress></label>
        <label>Движок<progress data-engine value="0" max="1"></progress></label>
        <p role="status" data-status></p><button data-play hidden disabled>Играть</button><button data-transfer disabled>Установить</button><details><summary>Подробности</summary><p data-details></p>
        <p data-version></p><p data-estimate style="font-size:11px;color:#a6aeb8">* Предварительная оценка по размеру файлов</p></details>
      </section>
    </main>
    <footer><span>LINEAGE II · SALVATION</span><span>Версия в разработке</span></footer>`;
  document.body.append(panel);
  const get=name=>panel.querySelector('[data-'+name+']');
  const status=get('status'),details=get('details'),progress=get('total'),button=get('play');
  const contentProgress=get('content'),engineProgress=get('engine');
  const mib=n=>(n/1048576).toFixed(1)+' МиБ';
  engineProgress.parentElement.hidden=!release;
  const transfer=get('transfer');
  const gate=createTransferGate();
  transfer.addEventListener('click',()=>{
    if(gate.paused){logEvent('Установка запущена или продолжена');gate.resume();transfer.textContent='Пауза';get('phase').textContent='Установка';}
    else {logEvent('Установка приостановлена');gate.pause();transfer.textContent='Продолжить';get('phase').textContent='Пауза';status.textContent='Текущие операции завершатся, новые ожидают продолжения.';}
  });
  const drawer=get('drawer');
  panel.dataset.page='home';
  const eventKey='l2-launcher-events-v1';
  let events=[];
  try {const saved=JSON.parse(localStorage.getItem(eventKey)||'[]');if(Array.isArray(saved))events=saved.filter(e=>typeof e?.message==='string'&&typeof e?.time==='string').slice(0,50);} catch {}
  function renderEvents(){
    get('events').replaceChildren();
    for(const event of events){const p=document.createElement('p');p.textContent=event.time+' · '+event.message;get('events').append(p);}
  }
  function logEvent(message){
    events.unshift({message,time:new Date().toLocaleString('ru-RU')});events=events.slice(0,50);
    try {localStorage.setItem(eventKey,JSON.stringify(events));} catch {}
    if(panel.dataset.page==='events')renderEvents();
  }
  logEvent('Игровой центр открыт');
  function selectPage(page){
    panel.dataset.page=page;
    for(const item of panel.querySelectorAll('[data-nav]'))item.setAttribute('aria-current',String(item.dataset.nav===page));
  }
  for(const nav of panel.querySelectorAll('[data-nav]'))nav.addEventListener('click',()=>{
    const page=nav.dataset.nav;
    drawer.hidden=true;
    selectPage(page);
    get('events').replaceChildren();
    if(page==='downloads'){get('details').parentElement.open=panel.dataset.state==='error';return;}
    if(page==='events'){get('drawer-title').textContent='События';get('drawer-text').textContent='Последние события клиента';renderEvents();drawer.hidden=false;return;}
    if(page==='home')return;
    get('drawer-title').textContent=page==='settings'?'Настройки клиента':'Помощь';
    get('drawer-text').textContent=page==='settings'?'Игровые настройки появятся здесь после подключения системы настроек клиента.':'При ошибке установки повторите попытку. Сохранённые ресурсы будут проверены повторно.';
    drawer.hidden=false;
  });
  get('dismiss').onclick=()=>{drawer.hidden=true;selectPage('home');};
  panel.addEventListener('keydown',event=>{if(event.key==='Escape'&&!drawer.hidden){drawer.hidden=true;selectPage('home');panel.querySelector('[data-nav=home]').focus();}});
  let manager;
  try {
    status.textContent='Проверка версии и хранилища…';
    manager=await openAssetManager(release?.manifest,{transport:release?.transport??null});
    const info=await manager.status();
    get('version').textContent='Контент: '+info.version.slice(0,12)+(release?' · Релиз: '+release.engineUrl.split('/').at(-2).slice(0,12):' · Движок вне установщика');
    if (!info.opfs) throw Error('Для установки требуется OPFS');
    const plan=await manager.plan();
    if (!plan.length) throw Error('Пустой набор установки');
    const directory=release ? await engineStorage() : null;
    const engineBytes=release ? release.files.reduce((sum,r)=>sum+r.bytes,0) : 0;
    const total=plan.reduce((sum,r)=>sum+r.bytes,0)+engineBytes;
    progress.max=Math.max(1,total);
    contentProgress.max=Math.max(1,total-engineBytes);
    engineProgress.max=Math.max(1,engineBytes);
    const estimate=await manager.estimate();
    if (release) estimate.missingBytes+=await estimateEngine(release,directory);
    if (estimate.availableBytes !== null && estimate.missingBytes > estimate.availableBytes)
      throw Error('Недостаточно места для обязательных ресурсов');
    get('size').textContent=mib(total);
    get('found').textContent=mib(Math.max(0,total-estimate.missingBytes));
    get('missing').textContent=mib(estimate.missingBytes);
    get('phase').textContent=estimate.missingBytes===0?'Готов к проверке':'Готов к установке';
    status.textContent='Нажмите «Установить», чтобы подготовить клиент';
    transfer.disabled=false;
    if(estimate.missingBytes===0){transfer.textContent='Проверить файлы';status.textContent='Файлы найдены. Проверьте клиент перед запуском.';}
    await gate.wait();
    let done=0, cursor=0, failure;
    const started=performance.now();
    function updateProgress() {
      progress.value=done;
      get('percent').textContent=Math.min(100,Math.floor(done/Math.max(1,total)*100))+'%';
      const rate=done/Math.max(0.001,(performance.now()-started)/1000);
      const eta=rate>0?Math.ceil((total-done)/rate):null;
      details.textContent=mib(done)+' / '+mib(total)+' проверено · '+mib(rate)+'/с проверки'+(eta===null?'':' · примерно '+eta+' сек.');
    }
    async function consume() {
      while (!failure && cursor<plan.length) {
        await gate.wait();
        if(failure || cursor>=plan.length) return;
        const record=plan[cursor++];
        try {
      status.textContent='Подготовка игровых ресурсов…';
      await manager.install(record.path);
      done+=record.bytes; contentProgress.value=done; updateProgress();
        } catch(error) { failure ??= error; gate.resume(); }
      }
    }
    await Promise.all(Array.from({length:Math.min(4,plan.length)},consume));
    if (failure) throw failure;
    let engine=null;
    if (release) {
      const buffers=[];
      for (const record of release.files) {
        await gate.wait();
        status.textContent='Подготовка движка…';
        const bytes=await installEngineFile(record,new URL(record.name,new URL(release.engineUrl,location.href)),directory);
        if(record.name==='l2_bevy_bg.wasm')buffers[1]=bytes;
        done+=record.bytes; engineProgress.value+=record.bytes; updateProgress();
      }
      engine={wasm:buffers[1]};
    }
    await gate.wait();
    transfer.disabled=true;
    status.textContent='Завершение установки…';
    await manager.finish();
    logEvent('Клиент готов к запуску');
    panel.dataset.state='ready';
    get('phase').textContent='Готов к запуску';
    get('percent').textContent='100%';
    status.textContent='Обязательные ресурсы готовы';
    transfer.hidden=true;
    button.hidden=false;
    button.disabled=false;
    await new Promise(resolve=>button.addEventListener('click',resolve,{once:true}));
    panel.remove();
    return {manager,engine};
  } catch(error) {
    gate.resume();
    transfer.disabled=true;
    transfer.hidden=true;
    manager?.close();
    logEvent('Ошибка подготовки клиента');
    panel.dataset.state='error';
    get('phase').textContent='Требуется повторная попытка';
    selectPage('downloads');
    drawer.hidden=true;
    status.textContent='Не удалось подготовить клиент. Повторите попытку.';
    details.textContent=String(error.message);
    details.parentElement.open=true;
    button.textContent='Повторить';
    button.disabled=false;
    button.addEventListener('click',()=>/^\/client\/[1-9][0-9]*\//.test(location.pathname)?location.assign('/'+location.search):location.reload(),{once:true});
    throw error;
  }
}
