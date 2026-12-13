import { AssetCache } from './asset-cache.mjs';
let opening;

self.onmessage = async ({data}) => {
  const {id, operation, path} = data;
  try {
    if (operation === 'init') {
      if (opening) throw Error('Already initialized');
      opening = AssetCache.open(data.manifest,undefined,data.transport);
      await opening;
      self.postMessage({id,status:true});
      return;
    }
    if (!opening) throw Error('Worker not initialized');
    const cache = await opening;
    if (operation === 'read') {
      const bytes = await cache.read(path);
      self.postMessage({id, bytes}, [bytes]);
    } else if (operation === 'finish') {
      self.postMessage({id,status:await cache.finishInstallation()});
    } else if (operation === 'estimate') {
      self.postMessage({id,status:await cache.installationEstimate()});
    } else if (operation === 'plan') {
      self.postMessage({id,status:cache.installationPlan()});
    } else if (operation === 'install') {
      self.postMessage({id,status:await cache.installOne(path)});
    } else if (operation === 'status') {
      self.postMessage({id, status:{version:cache.snapshot.version, assets:cache.snapshot.index.size, opfs:!!cache.directory, ...cache.stats,scheduler:cache.scheduler.status()}});
    } else throw Error('Unknown operation');
  } catch (error) {
    self.postMessage({id, error:String(error.message || error)});
  }
};
