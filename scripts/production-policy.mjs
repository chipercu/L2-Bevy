// Production serves only staged files, never the development roots.
export const productionBootstrapFiles=Object.freeze([
  'index.html','bootstrap.mjs','release-trust.mjs','startup-policy.mjs',
  'release-module-integrity.mjs','release-integrity-probe.mjs',
  'release-signature.mjs','release-freshness.mjs','client-release.mjs',
  'client-launcher.mjs','launcher-transfer.mjs','launcher-aden.svg',
  'asset-fetch.mjs','asset-manager.mjs','asset-manifest.mjs',
  'asset-cache.mjs','asset-worker.mjs','asset-session.mjs',
  'asset-scheduler.mjs','http-transfer.mjs','startup.mjs'
]);
export const packBootstrapFiles=Object.freeze(['l2pack.mjs','l2pack-index.mjs','l2pack-fetch.mjs']);
const bootstrapFiles=new Set([...productionBootstrapFiles,...packBootstrapFiles]);
export function productionPath(url){
  if(typeof url!=='string')return null;
  let decoded;
  try {decoded=decodeURIComponent(url.split('?')[0]);} catch {return null;}
  if(/[\x00-\x1f\x7f]/.test(decoded))return null;
  if(decoded==='/') return 'index.html';
  if(!decoded.startsWith('/')||decoded.includes('\\')||decoded.split('/').slice(1).some(p=>!p||p.startsWith('.'))) return null;
  const name=decoded.slice(1);
  if(bootstrapFiles.has(name)||name==='assets/distribution/release.signed.json') return name;
  if(/^assets\/distribution\/blobs\/[0-9a-f]{2}\/[0-9a-f]{64}$/.test(name)){
    const parts=name.split('/');
    return parts[3]===parts[4].slice(0,2)?name:null;
  }
  if(/^assets\/distribution\/packs\/[0-9a-f]{64}\.l2pack$/.test(name)) return name;
  if(/^assets\/distribution\/releases\/[0-9a-f]{64}\/(?:l2_bevy\.js|l2_bevy_bg\.wasm|snippets\/(?:[A-Za-z0-9_-][A-Za-z0-9_.-]*\/)*[A-Za-z0-9_-][A-Za-z0-9_.-]*\.(?:js|mjs))$/.test(name)) return name;
  return null;
}

export function productionTrustBytes(key){
  return Buffer.from('export const productionMode = true;\nexport const releaseTrustKey = Uint8Array.from(['+Array.from(key).join(',')+']);\n');
}
export function validateBootstrapRecords(records,withPacks=false){
  const expected=withPacks?[...productionBootstrapFiles,...packBootstrapFiles]:productionBootstrapFiles;
  if(!Array.isArray(records)||records.length!==expected.length) throw Error('Missing signed bootstrap records');
  for(const [i,name] of expected.entries()){
    const r=records[i];
    if(r?.name!==name||!Number.isSafeInteger(r.bytes)||r.bytes<0||typeof r.sha256!=='string'||!/^[0-9a-f]{64}$/.test(r.sha256)) throw Error('Invalid bootstrap record: '+name);
  }
  return records;
}
