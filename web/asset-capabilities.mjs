// Explicit browser diagnostics; does not request persistence without user action.
export async function storageStatus() {
  const storage = globalThis.navigator?.storage;
  const result = {secure:globalThis.isSecureContext === true,
    isolated:globalThis.crossOriginIsolated === true,
    workers:typeof Worker === 'function',
    sharedMemory:typeof SharedArrayBuffer === 'function',
    logicalProcessors:navigator.hardwareConcurrency || 1,
    opfsAvailable:typeof storage?.getDirectory === 'function',
    usage:null,quota:null,persisted:null};
  try { const estimate = await storage.estimate(); result.usage=estimate.usage ?? null; result.quota=estimate.quota ?? null; } catch {}
  try { result.persisted=await storage.persisted(); } catch {}
  return result;
}
export async function requestPersistence() {
  try { return await navigator.storage.persist(); } catch { return false; }
}
