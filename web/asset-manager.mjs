import {readHttp} from './http-transfer.mjs';
import { acquireStorageSession } from './asset-session.mjs';
import { AssetCache } from './asset-cache.mjs';
import { validateManifest } from './asset-manifest.mjs';
// Flags come from the actual WebGPU device enabled by Bevy. Before device
// creation or with an older release, retain the original verified record.
export function texturePath(index,path,features){
  if(!path.endsWith(".ktx2")||!index.has(path))return path;
  for(const [bit,prefix] of [[1,"desktop/bc/"],[2,"mobile/astc/"],[4,"mobile/etc2/"]]){
    if((features&bit)&&index.has(prefix+path))return prefix+path;
  }
  return path;
}
export async function openAssetManager(manifest,{
  transport=null,
  fetcher=globalThis.fetch.bind(globalThis),
  createWorker=()=>new Worker(new URL('./asset-worker.mjs',import.meta.url),{type:'module'})
}={}) {
  if (!manifest) {
    manifest=await readHttp('/assets/distribution/manifest.json',{fetcher,kind:'Manifest',json:true});
  }
  const {index}=await validateManifest(manifest);
  let textureFeatures=0;
  const session=await acquireStorageSession();
  let worker, fallback, failed=false, closed=false, next=0, recoveries=0;
  const pending=new Map();
  function fail(reason) {
    failed=true;
    worker?.terminate();
    for (const p of pending.values()) {clearTimeout(p.timer);p.reject(reason);}
    pending.clear();
  }
  function rpc(operation,path) {
    if (closed || failed) return Promise.reject(Error('Worker unavailable'));
    if (pending.size>=1024) return Promise.reject(Error('Asset backlog full'));
    return new Promise((resolve,reject)=>{
      const id=++next;
      const timer=setTimeout(()=>fail(Error('Asset worker timeout')),120000);
      pending.set(id,{resolve,reject,timer});
      try {worker.postMessage({id,operation,path,...(operation==='init'?{manifest,transport}:{})});}
      catch(error){fail(error);}
    });
  }
  try {
    worker=createWorker();
    worker.onmessage=({data})=>{
      const p=pending.get(data.id);
      if (!p) return;
      pending.delete(data.id);clearTimeout(p.timer);
      if (data.error) p.reject(Error(data.error));
      else p.resolve(data.bytes??data.status);
    };
    worker.onerror=()=>fail(Error('Asset worker failed'));
    worker.onmessageerror=()=>fail(Error('Asset worker message failed'));
    await rpc('init');
  } catch(error){fail(error);}
  async function main() {
    if (closed) throw Error('Asset manager closed');
    if (!fallback) {
      recoveries++;
      fallback=AssetCache.open(manifest,fetcher,transport);
    }
    return fallback;
  }
  async function call(operation,path) {
    if (closed) throw Error('Asset manager closed');
    if (!failed) {
      try {return await rpc(operation,path);}
      catch(error){if (!failed || closed) throw error;}
    }
    const cache=await main();
    if (closed) throw Error('Asset manager closed');
    switch(operation) {
      case 'read':return cache.read(path);
      case 'install':return cache.installOne(path);
      case 'plan':return cache.installationPlan();
      case 'estimate':return cache.installationEstimate();
      case 'finish':
        for (const record of cache.installationPlan()) {
          if (!cache.installed.has(record.sha256)) await cache.installOne(record.path);
        }
        return cache.finishInstallation();
      case 'status':return {version:cache.snapshot.version,assets:cache.snapshot.index.size,opfs:!!cache.directory,...cache.stats,scheduler:cache.scheduler.status()};
      default:throw Error('Unknown operation');
    }
  }
  return {
    get mode(){return failed?'main':'worker';},
    setTextureFeatures:flags=>{textureFeatures=flags&7;},
    hasBc5:path=>!!(textureFeatures&1)&&index.has(path)&&index.has("desktop/bc5/"+path),
    read:path=>call('read',texturePath(index,path,textureFeatures)),install:path=>call('install',path),
    plan:()=>call('plan'),estimate:()=>call('estimate'),finish:()=>call('finish'),
    status:async()=>({...await call('status'),mode:failed?'main':'worker',recoveries,storageProtected:session.protected}),
    close(){closed=true;fail(Error('Asset manager closed'));fallback?.then(cache=>cache.scheduler.close(),()=>{}); /* Keep lock until document unload: active main-thread writes may still finish. */}
  };
}
