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
const bootstrapFiles=new Set(productionBootstrapFiles);
export function productionPath(url){
  const decoded=decodeURIComponent(url.split('?')[0]);
  if(decoded==='/') return 'index.html';
  if(!decoded.startsWith('/')||decoded.includes('\\')||decoded.split('/').slice(1).some(p=>!p||p.startsWith('.'))) return null;
  const name=decoded.slice(1);
  if(bootstrapFiles.has(name)||name==='assets/distribution/release.signed.json') return name;
  if(/^assets\/distribution\/blobs\/[0-9a-f]{2}\/[0-9a-f]{64}$/.test(name)){
    const parts=name.split('/');
    return parts[3]===parts[4].slice(0,2)?name:null;
  }
  if(/^assets\/distribution\/releases\/[0-9a-f]{64}\/(?:l2_bevy\.js|l2_bevy_bg\.wasm|snippets\/(?:[A-Za-z0-9_-][A-Za-z0-9_.-]*\/)*[A-Za-z0-9_-][A-Za-z0-9_.-]*\.(?:js|mjs))$/.test(name)) return name;
  return null;
}
