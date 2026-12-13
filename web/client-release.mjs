import {validateReleaseFreshness,rememberRelease} from './release-freshness.mjs';
import {verifySignedRelease} from './release-signature.mjs';
import {readHttp} from './http-transfer.mjs';
import {sha256, validateManifest, verifyBytes} from './asset-manifest.mjs';
export async function validateRelease(value,contentVersion) {
  const hex=/^[0-9a-f]{64}$/;
  if (!value || ![1,2].includes(value.schema) || value.contentVersion!==contentVersion ||
      typeof value.releaseVersion!=='string' || !hex.test(value.releaseVersion) ||
      !Array.isArray(value.files) || value.files.length<2) throw Error('Client release mismatch');
  const names=new Set();
  const files=value.files.map((file,i)=>{
    if (!file || typeof file.name!=='string' || names.has(file.name) ||
        (i<2 ? file.name!==['l2_bevy.js','l2_bevy_bg.wasm'][i] :
          !/^snippets\/(?:[A-Za-z0-9_.-]+\/)*[A-Za-z0-9_.-]+$/.test(file.name) ||
          file.name.split('/').some(part=>part==='.'||part==='..')) ||
        !Number.isSafeInteger(file.bytes) || file.bytes<=0 ||
        typeof file.sha256!=='string' || !hex.test(file.sha256)) throw Error('Invalid release file');
    names.add(file.name);
    return {name:file.name,bytes:file.bytes,sha256:file.sha256};
  });
  const digest=await sha256(new TextEncoder().encode(JSON.stringify({contentVersion,files})));
  if (digest!==value.releaseVersion) throw Error('Release integrity mismatch');
  return '/assets/distribution/releases/'+digest+'/l2_bevy.js';
}
export async function resolveRelease(contentVersion) {
  return validateRelease(await readHttp('/assets/distribution/release.json',{kind:'Release',json:true}),contentVersion);
}

export async function openRelease({includePrevious=false,fetcher=globalThis.fetch.bind(globalThis),requireSignature=false,publicKey=null,rollbackOptions=undefined,descriptorUrl=null,expectedSequence=null}={}) {
  const signed=requireSignature||publicKey!==null;
  const value=await readHttp(descriptorUrl??('/assets/distribution/'+(signed?'release.signed.json':'release.json')),{kind:'Release',json:true,fetcher});
  const release=signed?await verifySignedRelease(value,publicKey):value;
  if (release.schema!==2) throw Error('Republish client release with --release');
  if(signed) validateReleaseFreshness(release);
  if(expectedSequence!==null&&(!signed||release.sequence!==expectedSequence))throw Error('Signed release sequence mismatch');
  const snapshot=await validateManifest(release.manifest);
  const engineUrl=await validateRelease(release,snapshot.version);
  let transport=null;
  if(signed&&release.transport!==undefined){
    const {validatePackIndex}=await import('./l2pack-index.mjs');
    transport=validatePackIndex(release.transport,snapshot);
  }
  let previous=null;
  if (includePrevious && release.previous !== undefined) {
    const old=release.previous;
    if (old?.schema!==2 || old.releaseVersion===release.releaseVersion) throw Error('Invalid previous release');
    const oldSnapshot=await validateManifest(old.manifest);
    const oldUrl=await validateRelease(old,oldSnapshot.version);
    previous={manifest:old.manifest,engineUrl:oldUrl,files:old.files};
  }
  if(signed) await rememberRelease(release,rollbackOptions);
  return {manifest:release.manifest,engineUrl,files:release.files,previous,...(transport?{transport}:{})};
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
  const bytes=await verifyBytes(record,await readHttp(url,{fetcher,kind:'Engine',timeoutMs:180000}));
  const handle=await directory.getFileHandle(record.sha256,{create:true});
  const writer=await handle.createWritable();
  try {await writer.write(bytes);await writer.close();}
  catch(error){await writer.abort().catch(()=>{});throw error;}
  return verifyBytes(record,await (await handle.getFile()).arrayBuffer());
}
