// Shared browser/Node manifest contract. No DOM or storage dependency.
const hex = /^[0-9a-f]{64}$/;
export async function sha256(bytes) {
  return Array.from(new Uint8Array(await crypto.subtle.digest('SHA-256', bytes)),
    b => b.toString(16).padStart(2,'0')).join('');
}
export async function validateManifest(value) {
  if (!value || value.schema !== 1 || !hex.test(value.contentVersion) ||
      !Array.isArray(value.assets)) throw Error('Invalid asset manifest');
  const index = new Map();
  const records = [];
  for (const record of value.assets) {
    const {path, bytes, sha256: digest} = record;
    if (typeof path !== 'string' || !path.split('/').every(s => s && s !== '.' && s !== '..' && !/[\\%?#\x00-\x1f]/.test(s)) ||
        path.startsWith('distribution/') || !Number.isSafeInteger(bytes) || bytes < 0 ||
        typeof digest !== 'string' || !hex.test(digest) || index.has(path))
      throw Error('Invalid asset record');
    const normalized = Object.freeze({path, bytes, sha256:digest});
    records.push(normalized);
    index.set(path, normalized);
  }
  if (await sha256(new TextEncoder().encode(JSON.stringify(records))) !== value.contentVersion)
    throw Error('Manifest version mismatch');
  return {version:value.contentVersion, index};
}
export async function verifyBytes(record, bytes) {
  if (bytes.byteLength !== record.bytes || await sha256(bytes) !== record.sha256)
    throw Error('Asset integrity mismatch: ' + record.path);
  return bytes;
}
