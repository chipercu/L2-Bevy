// Standalone publisher: node scripts/publish-assets.mjs
// Publish immutable blobs first, then replace the root manifest.
import { createHash, randomUUID } from 'node:crypto';
import { promises as fs } from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '../assets');
const output = path.join(root, 'distribution');
const hash = bytes => createHash('sha256').update(bytes).digest('hex');
async function atomicWrite(file, bytes) {
  await fs.mkdir(path.dirname(file), { recursive: true });
  const temp = file + '.' + randomUUID() + '.tmp';
  try {
    await fs.writeFile(temp, bytes, { flag: 'wx' });
    await fs.rename(temp, file);
  } finally { await fs.rm(temp, { force: true }); }
}
async function* walk(dir) {
  const entries = await fs.readdir(dir, { withFileTypes: true });
  entries.sort((a,b) => a.name < b.name ? -1 : a.name > b.name ? 1 : 0);
  for (const entry of entries) {
    const file = path.join(dir, entry.name);
    if (file === output || entry.isSymbolicLink()) continue;
    if (entry.isDirectory()) yield* walk(file);
    else if (entry.isFile() && /\.(bin|l2c|ktx2|wgsl|glb|json)$/i.test(entry.name)) yield file;
  }
}
const assets = [];
for await (const file of walk(root)) {
  const bytes = await fs.readFile(file);
  const sha256 = hash(bytes);
  const blob = path.join(output, 'blobs', sha256.slice(0,2), sha256);
  let existing;
  try { existing = await fs.readFile(blob); }
  catch (error) { if (error.code !== 'ENOENT') throw error; }
  if (!existing || hash(existing) !== sha256) await atomicWrite(blob, bytes);
  assets.push({ path: path.relative(root,file).split(path.sep).join('/'), bytes: bytes.length, sha256 });
}
// Provisional classification for the current two-region viewer.
const packages = [
  {id:'core',required:true,paths:[]},
  {id:'starter-world',required:true,paths:[]},
  {id:'streaming-content',required:false,paths:[]}
];
for (const asset of assets) {
  const group = asset.path.startsWith('world/prepared-v1/') ? 2 :
    asset.path.startsWith('world/') ? 1 : 0;
  packages[group].paths.push(asset.path);
}
const contentVersion = hash(JSON.stringify({assets,packages}));
await atomicWrite(path.join(output,'manifest.json'), JSON.stringify({schema:2,contentVersion,assets,packages},null,2)+'\n');
console.log('Published', assets.length, 'assets; version', contentVersion);
