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
    </style>
    <header><span>L2 · CLIENT LAUNCHER</span><span>WEBGPU / DEVELOPMENT</span></header>
    <main>
      <div class="hero"><div class="eyebrow">The world of Aden</div><h1>LINEAGE II</h1><div class="subtitle">SALVATION</div><div class="rule"></div><p class="intro">Возвращение в мир Аден. Подготовьте клиент к путешествию — необходимые ресурсы будут проверены и сохранены на этом устройстве.</p></div>
      <section class="install-card" aria-label="Установка клиента">
        <div class="state" data-phase>Подготовка</div><h2>Игровой клиент</h2>
        <div class="metrics"><div class="metric"><small>Размер</small><strong data-size>—</strong></div><div class="metric"><small>Найдено</small><strong data-found>—</strong></div><div class="metric"><small>Загрузить*</small><strong data-missing>—</strong></div></div>
        <label class="total"><span class="total-head">Общий прогресс <strong data-percent>0%</strong></span><progress data-total value="0" max="1"></progress></label>
        <label>Игровой контент<progress data-content value="0" max="1"></progress></label>
        <label>Движок<progress data-engine value="0" max="1"></progress></label>
        <p role="status" data-status></p><p data-details></p><button disabled>Играть</button>
        <p data-version></p><p data-estimate style="font-size:11px;color:#a6aeb8">* Предварительная оценка по размеру файлов</p>
      </section>
    </main>
    <footer><span>L2-BEVY · WORLD RECONSTRUCTION</span><span>Экспериментальная сборка</span></footer>`;
  document.body.append(panel);
  const get=name=>panel.querySelector('[data-'+name+']');
  const status=get('status'),details=get('details'),progress=get('total'),button=panel.querySelector('button');
  const contentProgress=get('content'),engineProgress=get('engine');
  const mib=n=>(n/1048576).toFixed(1)+' МиБ';
  engineProgress.parentElement.hidden=!release;
  let manager;
  try {
    status.textContent='Проверка версии и хранилища…';
    manager=await openAssetManager(release?.manifest);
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
    get('phase').textContent='Проверка и установка';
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
        const record=plan[cursor++];
        try {
      status.textContent='Проверка и установка: '+record.path;
      await manager.install(record.path);
      done+=record.bytes; contentProgress.value=done; updateProgress();
        } catch(error) { failure ??= error; }
      }
    }
    await Promise.all(Array.from({length:Math.min(4,plan.length)},consume));
    if (failure) throw failure;
    let engine=null;
    if (release) {
      const buffers=[];
      for (const record of release.files) {
        status.textContent='Проверка движка: '+record.name;
        buffers.push(await installEngineFile(record,new URL(record.name,new URL(release.engineUrl,location.href)),directory));
        done+=record.bytes; engineProgress.value+=record.bytes; updateProgress();
      }
      engine={js:buffers[0],wasm:buffers[1]};
    }
    status.textContent='Подтверждение установки…';
    await manager.finish();
    panel.dataset.state='ready';
    get('phase').textContent='Готов к запуску';
    get('percent').textContent='100%';
    status.textContent='Обязательные ресурсы готовы';
    button.disabled=false;
    await new Promise(resolve=>button.addEventListener('click',resolve,{once:true}));
    panel.remove();
    return {manager,engine};
  } catch(error) {
    manager?.close();
    panel.dataset.state='error';
    get('phase').textContent='Требуется повторная попытка';
    status.textContent='Ошибка установки: '+error.message;
    button.textContent='Повторить';
    button.disabled=false;
    button.addEventListener('click',()=>location.reload(),{once:true});
    throw error;
  }
}
