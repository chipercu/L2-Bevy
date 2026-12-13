import {openAssetManager} from './asset-manager.mjs';
import {engineStorage,estimateEngine,installEngineFile} from './client-release.mjs';
export async function launchInstaller(release) {
  const panel=document.createElement('section');
  panel.style.cssText='position:fixed;inset:0;z-index:3000;background:#10151c;color:#eee;display:grid;place-content:center;font:16px system-ui;padding:24px';
  panel.innerHTML='<h1>LINEAGE II</h1><h2>Установка клиента</h2><p data-version></p><p data-estimate></p><p role="status" data-status></p><label>Контент <progress data-content value="0" max="1"></progress></label><label>Движок <progress data-engine value="0" max="1"></progress></label><label>Общий прогресс <progress data-total value="0" max="1" style="width:min(480px,85vw)"></progress></label><p data-details></p><button disabled>Играть</button>';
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
    get('estimate').textContent='Всего: '+mib(total)+' · Предварительно найдено: '+mib(Math.max(0,total-estimate.missingBytes))+' · Требуется загрузить: '+mib(estimate.missingBytes)+' (оценка по размеру)';
    let done=0, cursor=0, failure;
    const started=performance.now();
    function updateProgress() {
      progress.value=done;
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
    status.textContent='Обязательные ресурсы готовы';
    button.disabled=false;
    await new Promise(resolve=>button.addEventListener('click',resolve,{once:true}));
    panel.remove();
    return {manager,engine};
  } catch(error) {
    manager?.close();
    status.textContent='Ошибка установки: '+error.message;
    button.textContent='Повторить';
    button.disabled=false;
    button.addEventListener('click',()=>location.reload(),{once:true});
    throw error;
  }
}
