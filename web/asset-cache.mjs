import {readHttp} from './http-transfer.mjs';
import { AssetScheduler } from './asset-scheduler.mjs';
import { validateManifest, verifyBytes } from './asset-manifest.mjs';
const base = '/assets/distribution/';
export class AssetCache {
  constructor(snapshot, directory = null, fetcher = globalThis.fetch.bind(globalThis), transport=null) {
    this.snapshot = snapshot;
    this.directory = directory;
    this.fetcher = fetcher;
    this.pending = new Map();
    this.packReader=null;
    this.packFailures=new Set();
    this.requiredDigests=new Set(this.installationPlan().map(r=>r.sha256));
    this.httpTimeoutMs = 45000;
    this.installed = new Set();
    this.scheduler = new AssetScheduler();
    this.stats = {hits:0, misses:0, networkBytes:0, storageErrors:0, cacheBytesRead:0, cacheBytesWritten:0, quotaErrors:0, httpTimeouts:0,packRequests:0,packFallbacks:0,packBytes:0};
  }
  static async open(manifest, fetcher = globalThis.fetch.bind(globalThis), transport=null) {
    if (!manifest) {
      manifest=await readHttp(base+'manifest.json',{fetcher,kind:'Manifest',json:true});
    }
    const snapshot = await validateManifest(manifest);
    let directory = null;
    try {
      const root = await navigator.storage.getDirectory();
      directory = await root.getDirectoryHandle('l2-assets-v1', {create:true});
    } catch { /* HTTP-only fallback */ }
    const cache = new AssetCache(snapshot, directory, fetcher);
    if(transport&&directory){
      const {PackReader}=await import('./l2pack-fetch.mjs');
      const {validatePackIndex}=await import('./l2pack-index.mjs');
      cache.packReader=new PackReader(validatePackIndex(transport,snapshot),fetcher);
    }
    // Keep immutable validated snapshots; never silently use a stale version.
    if (directory) {
      let writer;
      try {
        const manifests = await directory.getDirectoryHandle('manifests', {create:true});
        const handle = await manifests.getFileHandle(snapshot.version+'.json', {create:true});
        writer = await handle.createWritable();
        await writer.write(JSON.stringify(manifest));
        await writer.close();
      } catch {
        cache.stats.storageErrors++;
        if (writer) await writer.abort().catch(()=>{});
      }
    }
    return cache;
  }
  installationPlan() {
    // Schema 1 retains the original prototype policy.
    const required = this.snapshot.packages ? new Set(this.snapshot.packages.filter(p=>p.required).flatMap(p=>p.paths)) : null;
    const unique = new Map();
    for (const record of this.snapshot.index.values()) {
      if (required ? !required.has(record.path) : (record.path.startsWith('world/prepared-v1/') || record.path.includes('/terrain/chunks/'))) continue;
      if (!unique.has(record.sha256)) unique.set(record.sha256, record);
    }
    return [...unique.values()];
  }
  async installationEstimate() {
    const plan = this.installationPlan();
    let missingBytes = 0;
    for (const record of plan) {
      try {
        const file = await (await this.directory.getFileHandle(record.sha256)).getFile();
        if (file.size !== record.bytes) missingBytes += record.bytes;
      } catch { missingBytes += record.bytes; }
    }
    let availableBytes = null;
    try {
      const {usage, quota} = await navigator.storage.estimate();
      if (Number.isFinite(usage) && Number.isFinite(quota))
        availableBytes = Math.max(0, quota-usage);
    } catch {}
    return {missingBytes, availableBytes};
  }
  async installOne(path) {
    if (!this.directory) throw Error('OPFS unavailable');
    const record = this.snapshot.index.get(path);
    if (!record) throw Error('Unknown installation resource');
    await this.read(path,true);
    const file = await (await this.directory.getFileHandle(record.sha256)).getFile();
    await verifyBytes(record, await file.arrayBuffer());
    this.installed.add(record.sha256);
    return record.bytes;
  }
  async finishInstallation() {
    const plan = this.installationPlan();
    if (!this.directory || !plan.length || plan.some(r=>!this.installed.has(r.sha256)))
      throw Error('Installation has not been verified');
    const dir = await this.directory.getDirectoryHandle('installations',{create:true});
    const handle = await dir.getFileHandle(this.snapshot.version+'.json',{create:true});
    const writer = await handle.createWritable();
    try {
      await writer.write(JSON.stringify({schema:1,version:this.snapshot.version,verifiedAt:new Date().toISOString(),assets:plan.length}));
      await writer.close();
    } catch(error) {
      await writer.abort().catch(()=>{});
      throw error;
    }
    return true;
  }
  async read(path,install=false) {
    const record = this.snapshot.index.get(path);
    if (!record) throw Error('Asset not in snapshot: '+path);
    const key = record.sha256;
    if (!this.pending.has(key)) {
      const job = this.scheduler.run(record.bytes, () => this.load(record,install));
      this.pending.set(key,job);
      job.then(()=>this.pending.delete(key),()=>this.pending.delete(key));
    }
    // Each consumer owns its buffer, including when transferred to a worker.
    return (await this.pending.get(key)).slice(0);
  }
  async load(record,install=false) {
    const key = record.sha256;
    if (this.directory) {
      try {
        const handle = await this.directory.getFileHandle(key);
        const file = await handle.getFile();
        if (file.size !== record.bytes) throw Error('Cached size mismatch');
        const bytes = await verifyBytes(record, await file.arrayBuffer());
        this.stats.hits++;
        this.stats.cacheBytesRead += bytes.byteLength;
        return bytes;
      } catch (e) { if (e.name !== 'NotFoundError') this.stats.storageErrors++; }
    }
    this.stats.misses++;
    if(install&&this.packReader&&this.requiredDigests.has(key)){
      const pack=this.packReader.byBlob.get(key);
      if(pack&&!this.packFailures.has(pack.sha256)&&pack.blobs.every(d=>this.requiredDigests.has(d))){
        try{
          const packed=await this.packReader.read(key,async(decoded,p)=>{
            this.stats.packRequests++;this.stats.packBytes+=p.bytes;this.stats.networkBytes+=p.bytes;
            for(const [digest,blob] of decoded)await this.store(digest,blob);
          });
          if(packed){await verifyBytes(record,packed);return packed;}
        }catch{this.packFailures.add(pack.sha256);this.stats.packFallbacks++;}
      }
    }
    const controller=new AbortController();
    const timer=setTimeout(()=>controller.abort(),this.httpTimeoutMs);
    let bytes;
    try {
      const response=await this.fetcher(base+'blobs/'+key.slice(0,2)+'/'+key,{signal:controller.signal});
      if (!response.ok) throw Error('Asset HTTP '+response.status);
      bytes=await response.arrayBuffer();
    } catch(error) {
      if (controller.signal.aborted) {
        this.stats.httpTimeouts++;
        throw Error('Asset HTTP timeout');
      }
      throw error;
    } finally {clearTimeout(timer);}
    this.stats.networkBytes += bytes.byteLength;
    await verifyBytes(record, bytes);
    await this.store(key,bytes);
    return bytes;
  }
  async store(key,bytes){
    if (this.directory) {
      let writer;
      try {
        const handle = await this.directory.getFileHandle(key,{create:true});
        writer = await handle.createWritable();
        await writer.write(bytes);
        await writer.close();
        this.stats.cacheBytesWritten += bytes.byteLength;
      } catch (error) {
        if (error.name === 'QuotaExceededError') this.stats.quotaErrors++;
        this.stats.storageErrors++;
        if (writer) await writer.abort().catch(()=>{});
      }
    }
  }
}
