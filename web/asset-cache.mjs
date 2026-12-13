import { AssetScheduler } from './asset-scheduler.mjs';
import { validateManifest, verifyBytes } from './asset-manifest.mjs';
const base = '/assets/distribution/';
export class AssetCache {
  constructor(snapshot, directory = null, fetcher = globalThis.fetch.bind(globalThis)) {
    this.snapshot = snapshot;
    this.directory = directory;
    this.fetcher = fetcher;
    this.pending = new Map();
    this.httpTimeoutMs = 45000;
    this.installed = new Set();
    this.scheduler = new AssetScheduler();
    this.stats = {hits:0, misses:0, networkBytes:0, storageErrors:0, cacheBytesRead:0, cacheBytesWritten:0, quotaErrors:0, httpTimeouts:0};
  }
  static async open(manifest, fetcher = globalThis.fetch.bind(globalThis)) {
    if (!manifest) {
      const response = await fetcher(base+'manifest.json', {cache:'no-store'});
      if (!response.ok) throw Error('Manifest HTTP '+response.status);
      manifest = await response.json();
    }
    const snapshot = await validateManifest(manifest);
    let directory = null;
    try {
      const root = await navigator.storage.getDirectory();
      directory = await root.getDirectoryHandle('l2-assets-v1', {create:true});
    } catch { /* HTTP-only fallback */ }
    const cache = new AssetCache(snapshot, directory, fetcher);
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
      if (required ? !required.has(record.path) : record.path.startsWith('world/prepared-v1/')) continue;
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
    await this.read(path);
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
  async read(path) {
    const record = this.snapshot.index.get(path);
    if (!record) throw Error('Asset not in snapshot: '+path);
    const key = record.sha256;
    if (!this.pending.has(key)) {
      const job = this.scheduler.run(record.bytes, () => this.load(record));
      this.pending.set(key,job);
      job.then(()=>this.pending.delete(key),()=>this.pending.delete(key));
    }
    // Each consumer owns its buffer, including when transferred to a worker.
    return (await this.pending.get(key)).slice(0);
  }
  async load(record) {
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
    return bytes;
  }
}
