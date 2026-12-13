// Shared browser/Node manifest contract. No DOM or storage dependency.
const hex = /^[0-9a-f]{64}$/;
export async function sha256(bytes) {
  return Array.from(new Uint8Array(await crypto.subtle.digest('SHA-256', bytes)),
    b => b.toString(16).padStart(2,'0')).join('');
}
export async function validateManifest(value) {
  if (!value || ![1,2].includes(value.schema) || typeof value.contentVersion !== 'string' || !hex.test(value.contentVersion) ||
      !Array.isArray(value.assets)) throw Error('Invalid asset manifest');
  const index = new Map();
  const records = [];
  const sizes = new Map();
  for (const record of value.assets) {
    const {path, bytes, sha256: digest} = record;
    if (typeof path !== 'string' || !path.split('/').every(s => s && s !== '.' && s !== '..' && !/[\\%?#\x00-\x1f]/.test(s)) ||
        path.startsWith('distribution/') || !Number.isSafeInteger(bytes) || bytes < 0 ||
        typeof digest !== 'string' || !hex.test(digest) || index.has(path))
      throw Error('Invalid asset record');
    if (sizes.has(digest) && sizes.get(digest)!==bytes) throw Error('Conflicting blob sizes');
    sizes.set(digest,bytes);
    const normalized = Object.freeze({path, bytes, sha256:digest});
    records.push(normalized);
    index.set(path, normalized);
  }
  let packages = null;
  if (value.schema === 2) {
    if (!Array.isArray(value.packages)) throw Error('Missing packages');
    const names = new Set(), assigned = new Set();
    packages = value.packages.map(p => {
      if (!p || typeof p.id !== 'string' || !/^[a-z][a-z0-9-]*$/.test(p.id) || names.has(p.id) ||
          typeof p.required !== 'boolean' || !Array.isArray(p.paths)) throw Error('Invalid package');
      names.add(p.id);
      for (const path of p.paths) {
        if (!index.has(path) || assigned.has(path)) throw Error('Invalid package membership');
        assigned.add(path);
      }
      return Object.freeze({id:p.id,required:p.required,paths:Object.freeze([...p.paths])});
    });
    if (assigned.size !== index.size || !packages.some(p=>p.required && p.paths.length))
      throw Error('Incomplete package coverage');
    Object.freeze(packages);
  }
  const payload = value.schema === 2 ? {assets:records,packages} : records;
  if (await sha256(new TextEncoder().encode(JSON.stringify(payload))) !== value.contentVersion)
    throw Error('Manifest version mismatch');
  return {version:value.contentVersion, index, packages};
}
export async function verifyBytes(record, bytes) {
  if (bytes.byteLength !== record.bytes || await sha256(bytes) !== record.sha256)
    throw Error('Asset integrity mismatch: ' + record.path);
  return bytes;
}
