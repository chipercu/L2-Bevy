import { AssetCache } from './asset-cache.mjs';
// Explicit experimental API; does not intercept unrelated browser requests.
export async function openAssetManager() {
  let worker;
  const pending = new Map();
  let next = 0;
  let closed = false;
  function close(reason = Error('Asset worker closed')) {
    closed = true;
    worker?.terminate();
    for (const p of pending.values()) { clearTimeout(p.timer); p.reject(reason); }
    pending.clear();
  }
  function call(operation, path) {
    if (closed) return Promise.reject(Error('Asset worker closed'));
    if (pending.size >= 1024) return Promise.reject(Error('Asset worker queue full'));
    return new Promise((resolve,reject) => {
      const id = ++next;
      const timer = setTimeout(()=>close(Error('Asset worker timeout')),30000);
      pending.set(id,{resolve,reject,timer});
      try { worker.postMessage({id,operation,path}); }
      catch (error) { close(error); }
    });
  }
  try {
    worker = new Worker(new URL('./asset-worker.mjs',import.meta.url),{type:'module'});
    worker.onmessage = ({data}) => {
      const p = pending.get(data.id);
      if (!p) return;
      pending.delete(data.id);
      clearTimeout(p.timer);
      if (data.error) p.reject(Error(data.error));
      else p.resolve(data.bytes ?? data.status);
    };
    worker.onerror = () => close(Error('Asset worker failed'));
    worker.onmessageerror = () => close(Error('Asset worker message failed'));
    await call('status');
    return {mode:'worker',finish:()=>call('finish'),estimate:()=>call('estimate'),plan:()=>call('plan'),install:path=>call('install',path),read:path=>call('read',path),status:()=>call('status'),close};
  } catch {
    close();
    const cache = await AssetCache.open();
    return {mode:'main',finish:()=>cache.finishInstallation(),estimate:()=>cache.installationEstimate(),plan:async()=>cache.installationPlan(),install:path=>cache.installOne(path),read:path=>cache.read(path),status:async()=>({version:cache.snapshot.version,assets:cache.snapshot.index.size,opfs:!!cache.directory,...cache.stats,scheduler:cache.scheduler.status()}),close(){}};
  }
}
