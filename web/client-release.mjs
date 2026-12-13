import {sha256, validateManifest, verifyBytes} from './asset-manifest.mjs';
export async function validateRelease(value,contentVersion) {
  const hex=/^[0-9a-f]{64}$/;
  if (!value || ![1,2].includes(value.schema) || value.contentVersion!==contentVersion ||
      typeof value.releaseVersion!=='string' || !hex.test(value.releaseVersion) ||
      !Array.isArray(value.files) || value.files.length!==2) throw Error('Client release mismatch');
  const files=value.files.map((file,i)=>{
    if (file?.name!==['l2_bevy.js','l2_bevy_bg.wasm'][i] ||
        !Number.isSafeInteger(file.bytes) || file.bytes<=0 ||
        typeof file.sha256!=='string' || !hex.test(file.sha256)) throw Error('Invalid release file');
    return {name:file.name,bytes:file.bytes,sha256:file.sha256};
  });
  const digest=await sha256(new TextEncoder().encode(JSON.stringify({contentVersion,files})));
  if (digest!==value.releaseVersion) throw Error('Release integrity mismatch');
  return '/assets/distribution/releases/'+digest+'/l2_bevy.js';
}
export async function resolveRelease(contentVersion) {
  const response=await fetch('/assets/distribution/release.json',{cache:'no-store'});
  if (!response.ok) throw Error('Release HTTP '+response.status);
  return validateRelease(await response.json(),contentVersion);
}

export async function openRelease({includePrevious=false}={}) {
  const response=await fetch('/assets/distribution/release.json',{cache:'no-store'});
  if (!response.ok) throw Error('Release HTTP '+response.status);
  const release=await response.json();
  if (release.schema!==2) throw Error('Republish client release with --release');
  const snapshot=await validateManifest(release.manifest);
  const engineUrl=await validateRelease(release,snapshot.version);
  let previous=null;
  if (includePrevious && release.previous !== undefined) {
    const old=release.previous;
    if (old?.schema!==2 || old.releaseVersion===release.releaseVersion) throw Error('Invalid previous release');
    const oldSnapshot=await validateManifest(old.manifest);
    const oldUrl=await validateRelease(old,oldSnapshot.version);
    previous={manifest:old.manifest,engineUrl:oldUrl,files:old.files};
  }
  return {manifest:release.manifest,engineUrl,files:release.files,previous};
}

export async function engineStorage() {
  const root=await navigator.storage.getDirectory();
  return root.getDirectoryHandle('l2-engine-v1',{create:true});
}
export async function estimateEngine(release,directory) {
  let missing=0;
  for (const record of release.files) {
    try {
      const file=await (await directory.getFileHandle(record.sha256)).getFile();
      if (file.size!==record.bytes) missing+=record.bytes;
    } catch {missing+=record.bytes;}
  }
  return missing;
}
export async function installEngineFile(record,url,directory,fetcher=globalThis.fetch.bind(globalThis)) {
  try {
    const file=await (await directory.getFileHandle(record.sha256)).getFile();
    return await verifyBytes(record,await file.arrayBuffer());
  } catch { /* Missing or damaged: repair from immutable release. */ }
  const response=await fetcher(url,{cache:'no-store'});
  if (!response.ok) throw Error('Engine HTTP '+response.status);
  const bytes=await verifyBytes(record,await response.arrayBuffer());
  const handle=await directory.getFileHandle(record.sha256,{create:true});
  const writer=await handle.createWritable();
  try {await writer.write(bytes);await writer.close();}
  catch(error){await writer.abort().catch(()=>{});throw error;}
  return verifyBytes(record,await (await handle.getFile()).arrayBuffer());
}
