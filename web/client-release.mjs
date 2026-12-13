import {sha256, validateManifest} from './asset-manifest.mjs';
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

export async function openRelease() {
  const response=await fetch('/assets/distribution/release.json',{cache:'no-store'});
  if (!response.ok) throw Error('Release HTTP '+response.status);
  const release=await response.json();
  if (release.schema!==2) throw Error('Republish client release with --release');
  const snapshot=await validateManifest(release.manifest);
  const engineUrl=await validateRelease(release,snapshot.version);
  return {manifest:release.manifest,engineUrl};
}
