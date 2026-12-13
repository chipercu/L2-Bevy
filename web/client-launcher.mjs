import {openAssetManager} from './asset-manager.mjs';
import {engineStorage,estimateEngine,installEngineFile} from './client-release.mjs';
export async function launchInstaller(release) {
  const panel=document.createElement('section');
  panel.style.cssText='position:fixed;inset:0;z-index:3000;background:#10151c;color:#eee;display:grid;place-content:center;font:16px system-ui;padding:24px';
  panel.innerHTML='<h1>LINEAGE II</h1><h2>Установка клиента</h2><p></p><progress value="0" max="1" style="width:min(480px,85vw)"></progress><p></p><button disabled>Играть</button>';
  document.body.append(panel);
  const [status,details]=panel.querySelectorAll('p');
  const progress=panel.querySelector('progress'), button=panel.querySelector('button');
  let manager;
  try {
    status.textContent='Проверка версии и хранилища…';
    manager=await openAssetManager(release?.manifest);
    const info=await manager.status();
    if (!info.opfs) throw Error('Для установки требуется OPFS');
    const plan=await manager.plan();
    if (!plan.length) throw Error('Пустой набор установки');
    const directory=release ? await engineStorage() : null;
    const engineBytes=release ? release.files.reduce((sum,r)=>sum+r.bytes,0) : 0;
    const total=plan.reduce((sum,r)=>sum+r.bytes,0)+engineBytes;
    progress.max=Math.max(1,total);
    const estimate=await manager.estimate();
    if (release) estimate.missingBytes+=await estimateEngine(release,directory);
    if (estimate.availableBytes !== null && estimate.missingBytes > estimate.availableBytes)
      throw Error('Недостаточно места для обязательных ресурсов');
    details.textContent='Предварительно требуется '+(estimate.missingBytes/1048576).toFixed(1)+' МиБ';
    let done=0, cursor=0, failure;
    const started=performance.now();
    async function consume() {
      while (!failure && cursor<plan.length) {
        const record=plan[cursor++];
        try {
      status.textContent='Проверка и установка: '+record.path;
      await manager.install(record.path);
      done+=record.bytes; progress.value=done;
      const rate=done/1048576/Math.max(0.001,(performance.now()-started)/1000);
      details.textContent=(done/1048576).toFixed(1)+' / '+(total/1048576).toFixed(1)+' МиБ проверено · '+rate.toFixed(1)+' МиБ/с';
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
        done+=record.bytes; progress.value=done;
        details.textContent=(done/1048576).toFixed(1)+' / '+(total/1048576).toFixed(1)+' МиБ проверено';
      }
      engine={js:buffers[0],wasm:buffers[1]};
    }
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
