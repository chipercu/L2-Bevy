import { validateManifest, verifyBytes } from './asset-manifest.mjs';
const base = '/assets/distribution/';
export class AssetCache {
  constructor(snapshot, directory = null, fetcher = globalThis.fetch.bind(globalThis)) {
    this.snapshot = snapshot;
    this.directory = directory;
    this.fetcher = fetcher;
    this.pending = new Map();
    this.stats = {hits:0, misses:0, networkBytes:0, storageErrors:0};
  }
  static async open() {
    const response = await fetch(base+'manifest.json', {cache:'no-store'});
    if (!response.ok) throw Error('Manifest HTTP '+response.status);
    const snapshot = await validateManifest(await response.json());
    let directory = null;
    try {
      const root = await navigator.storage.getDirectory();
      directory = await root.getDirectoryHandle('l2-assets-v1', {create:true});
    } catch { /* HTTP-only fallback */ }
    return new AssetCache(snapshot, directory);
  }
  async read(path) {
    const record = this.snapshot.index.get(path);
    if (!record) throw Error('Asset not in snapshot: '+path);
    const key = record.sha256;
    if (!this.pending.has(key)) {
      const job = this.load(record);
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
        return bytes;
      } catch (e) { if (e.name !== 'NotFoundError') this.stats.storageErrors++; }
    }
    this.stats.misses++;
    const response = await this.fetcher(base+'blobs/'+key.slice(0,2)+'/'+key);
    if (!response.ok) throw Error('Asset HTTP '+response.status);
    const bytes = await response.arrayBuffer();
    this.stats.networkBytes += bytes.byteLength;
    await verifyBytes(record, bytes);
    if (this.directory) {
      let writer;
      try {
        const handle = await this.directory.getFileHandle(key,{create:true});
        writer = await handle.createWritable();
        await writer.write(bytes);
        await writer.close();
      } catch {
        this.stats.storageErrors++;
        if (writer) await writer.abort().catch(()=>{});
      }
    }
    return bytes;
  }
}
