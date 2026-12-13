import {openAssetManager} from './asset-manager.mjs';
export async function launchInstaller() {
  const panel=document.createElement('section');
  panel.style.cssText='position:fixed;inset:0;z-index:3000;background:#10151c;color:#eee;display:grid;place-content:center;font:16px system-ui;padding:24px';
  panel.innerHTML='<h1>LINEAGE II</h1><h2>Установка клиента</h2><p></p><progress value="0" max="1" style="width:min(480px,85vw)"></progress><p></p><button disabled>Играть</button>';
  document.body.append(panel);
  const [status,details]=panel.querySelectorAll('p');
  const progress=panel.querySelector('progress'), button=panel.querySelector('button');
  let manager;
  try {
    status.textContent='Проверка версии и хранилища…';
    manager=await openAssetManager();
    const info=await manager.status();
    if (!info.opfs) throw Error('Для установки требуется OPFS');
    const plan=await manager.plan();
    if (!plan.length) throw Error('Пустой набор установки');
    const total=plan.reduce((sum,r)=>sum+r.bytes,0);
    progress.max=Math.max(1,total);
    let done=0;
    for (const record of plan) {
      status.textContent='Проверка и установка: '+record.path;
      await manager.install(record.path);
      done+=record.bytes; progress.value=done;
      details.textContent=(done/1048576).toFixed(1)+' / '+(total/1048576).toFixed(1)+' МиБ проверено';
    }
    status.textContent='Обязательные ресурсы готовы';
    button.disabled=false;
    await new Promise(resolve=>button.addEventListener('click',resolve,{once:true}));
    panel.remove();
    return manager;
  } catch(error) {
    manager?.close();
    status.textContent='Ошибка установки: '+error.message;
    button.textContent='Повторить';
    button.disabled=false;
    button.addEventListener('click',()=>location.reload(),{once:true});
    throw error;
  }
}
