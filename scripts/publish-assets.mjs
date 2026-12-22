// Standalone publisher: node scripts/publish-assets.mjs
// Publish immutable blobs first, then replace the root manifest.
import {spawn,execFileSync} from 'node:child_process';
import {pipeline} from 'node:stream/promises';
import { createHash, randomUUID } from 'node:crypto';
import { promises as fs } from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '../assets');
const production=process.argv.includes('--production');
const preview=process.argv.includes('--local-preview');
if(preview&&(production||!process.argv.includes('--release')))throw Error('Expected local --release only');
const output = preview ? path.resolve(root,'../target/release-preview/distribution') : production ? path.resolve(root,'../target/release-web/distribution') : path.join(root,'distribution');
const hash = bytes => createHash('sha256').update(bytes).digest('hex');
async function atomicWrite(file, bytes) {
  await fs.mkdir(path.dirname(file), { recursive: true });
  const temp = file + '.' + randomUUID() + '.tmp';
  try {
    await fs.writeFile(temp, bytes, { flag: 'wx' });
    await fs.rename(temp, file);
  } finally { await fs.rm(temp, { force: true }); }
}
// The build tool only sees engine metadata and runtime bytes. Signing stays here.
const project=path.dirname(root);
const worker=path.join(project,'.local/editor-tools/l2-build.exe');
const mode=production?'production':preview?'preview':process.argv.includes('--release')?'release':'assets';
const bspPath="world/regions/17_22/bsp/scene.l2b";
const {L2_RELEASE_SIGNING_KEY:unusedKey,...buildEnv}=process.env;
const options={cwd:project,windowsHide:true,env:buildEnv};
function native(command,input){
  return execFileSync(worker,[command,mode],{...options,input,encoding:"utf8",maxBuffer:64*1024*1024});
}
function size(value){
  const header=Buffer.alloc(4);
  header.writeUInt32LE(value);
  return header;
}
async function* frames(files,rows){
  const engine=Buffer.from(JSON.stringify(files));
  yield size(engine.length);yield engine;
  for await(const [name,bytes] of rows){
    const path=Buffer.from(name);
    if(!path.length)throw Error("Empty asset name");
    yield size(path.length);yield path;
    yield size(bytes.length);yield bytes;
  }
  yield size(0);
}
async function publishPayloads(files,rows){
  const child=spawn(worker,["publish-stream",mode],{...options,stdio:["pipe","pipe","pipe"]});
  const output=[],errors=[];
  child.stdout.on("data",chunk=>output.push(chunk));
  child.stderr.on("data",chunk=>errors.push(chunk));
  const closed=new Promise((resolve,reject)=>{
    child.once("error",reject);
    child.once("close",resolve);
  });
  const [input,exit]=await Promise.allSettled([pipeline(frames(files,rows),child.stdin),closed]);
  if(exit.status==="rejected")throw exit.reason;
  if(input.status==="rejected"&&input.reason.code!=="EPIPE")throw input.reason;
  if(exit.value!==0)throw Error(Buffer.concat(errors).toString()||"l2-build failed");
  if(input.status==="rejected")throw input.reason;
  return JSON.parse(Buffer.concat(output));
}
const signingKeyPath=preview?null:process.env.L2_RELEASE_SIGNING_KEY;
if(signingKeyPath && !process.argv.includes('--release')) throw Error('Signing requires --release');
let signingKey=null;
if(signingKeyPath){
  const keyFile=await fs.realpath(signingKeyPath);
  const project=await fs.realpath(path.dirname(root));
  const relative=path.relative(project,keyFile);
  if(relative===''||(!path.isAbsolute(relative)&&relative!=='..'&&!relative.startsWith('..'+path.sep))) throw Error('Signing key must be outside project');
  signingKey=await fs.readFile(keyFile);
  const {createPrivateKey}=await import('node:crypto');
  if(createPrivateKey(signingKey).asymmetricKeyType!=='ed25519') throw Error('Expected Ed25519 signing key');
}
if(process.argv.includes('--production')&&(!signingKey||!process.argv.includes('--release'))) throw Error('Production requires signed --release');
const sequence=Number(process.env.L2_RELEASE_SEQUENCE);
if(signingKey&&(!Number.isSafeInteger(sequence)||sequence<1)) throw Error('Set positive L2_RELEASE_SEQUENCE for signed publication');
// Serialize production publishers before reading the previous sequence.
let publicationLock;
const lockPath=path.join(path.dirname(output),'.publish.lock');
if(production){
  await fs.mkdir(path.dirname(output),{recursive:true});
  publicationLock=await fs.open(lockPath,'wx');
}
try {
if(production){
  const {createPublicKey,verify}=await import('node:crypto');
  let old;
  try {old=JSON.parse(await fs.readFile(path.join(output,'release.signed.json'),'utf8'));}
  catch(error){if(error.code!=='ENOENT')throw error;}
  if(old){
    if(old.schema!==1||typeof old.payload!=='string'||typeof old.signature!=='string'||!/^[0-9a-f]{128}$/.test(old.signature)||!verify(null,Buffer.from(old.payload),createPublicKey(signingKey),Buffer.from(old.signature,'hex'))) throw Error('Previous production signature invalid');
    const previous=JSON.parse(old.payload);
    if(!Number.isSafeInteger(previous.sequence)||sequence<=previous.sequence) throw Error('Production sequence must increase');
  }
}
// Fail before writing distribution files if the production engine is invalid.
let auditedWasmDigest=null;
if(production){
  const {auditWasm}=await import('./audit-wasm.mjs');
  const bytes=await fs.readFile(path.resolve(root,'../target/release-web/pkg/l2_bevy_bg.wasm'));
  if(!auditWasm(bytes).passed)throw Error('Production WASM audit failed');
  auditedWasmDigest=hash(bytes);
}
let pkg;
const files = [];
// Validate and inventory engine files before mutating the distribution.
if(process.argv.includes('--release')) {
  pkg = path.resolve(root,production||preview?'../target/release-web/pkg':'../web/pkg');

  if(production&&await fs.realpath(pkg)!==pkg)throw Error('Unexpected production package link');
  const names=['l2_bevy.js','l2_bevy_bg.wasm'];
  const {productionPath}=production||preview?await import('./production-policy.mjs'):{};
  async function collect(dir) {
    for(const entry of (await fs.readdir(path.join(pkg,dir),{withFileTypes:true})).sort((a,b)=>a.name<b.name?-1:a.name>b.name?1:0)){
      const name=dir+'/'+entry.name;
      if(entry.isSymbolicLink()) throw Error('Unexpected symlink in engine package');
      if(entry.isDirectory()) await collect(name);
      else if(entry.isFile()) {
        if((production||preview)&&!productionPath('/assets/distribution/releases/'+'0'.repeat(64)+'/'+name)) throw Error('Unexpected production engine file: '+name);
        names.push(name);
      }
    }
  }
  let snippets;
  try {snippets=await fs.lstat(path.join(pkg,'snippets'));} catch(error){if(error.code!=='ENOENT')throw error;}
  if(snippets){
    if(snippets.isSymbolicLink()||!snippets.isDirectory())throw Error('Invalid snippets directory');
    await collect('snippets');
  }
  for (const name of names) {
    const file=path.join(pkg,name);
    if(production&&(!(await fs.lstat(file)).isFile()||await fs.realpath(file)!==file))throw Error('Unexpected production engine link: '+name);
    const bytes = await fs.readFile(file);
    const digest=hash(bytes);
    if(production&&name==='l2_bevy_bg.wasm'&&digest!==auditedWasmDigest)throw Error('WASM changed after production audit');
    files.push({name,bytes:bytes.length,sha256:digest});
  }
}
const {files:names,hasBsp,hasStatic}=JSON.parse(native("inventory"));
async function* inventory(){
  // Compile from the local library before packaging. A staging directory
  // with only assets remains publishable without any editor dependencies.
  const project=path.dirname(root);
  const content=await fs.stat(path.join(project,"content/.registry/registry.json")).then(s=>s.isFile(),e=>{
    if(e.code==="ENOENT")return false;
    throw e;
  });
  let overrides;
  if(content&&process.argv.includes("--release")){
    const {terrainAssets}=await import("./material-store.mjs");
    overrides=new Map(terrainAssets(project));
    if(hasBsp){
      const {openProject}=await import("./bsp-project.mjs");
      overrides.set(bspPath,(await openProject(project)).release());
    }
  }
  if(process.argv.includes("--release")&&await fs.stat(path.join(project,"content/Maps/17_22/Lighting/lights.json"))
    .then(s=>s.isFile(),e=>{if(e.code==="ENOENT")return false;throw e})){
    const {lightStore}=await import("./light-store.mjs");
    overrides??=new Map();
    overrides.set("world/environment/lights.l2e",lightStore(project).load().data);
  }
  if(overrides?.has(bspPath)){
    const lampPath="world/environment/lights.l2e";
    const bytes=overrides.get(lampPath)??await fs.readFile(path.join(root,lampPath))
      .catch(e=>{if(e.code!=="ENOENT")throw e});
    if(bytes){
      const {bakeLights}=await import("./light-store.mjs");
      overrides.set(lampPath,bakeLights(project,bytes,overrides.get(bspPath)));
    }
  }
  for(const name of names){
    yield [name,overrides?.get(name)??await fs.readFile(path.join(root,name))];
    overrides?.delete(name);
  }
  if(overrides?.size)throw Error("Missing world assets: "+[...overrides.keys()].join(", "));
  if(hasStatic){
    const {staticAssets}=await import("./publish-static.mjs");
    yield* staticAssets(path.dirname(root));
  }
}
async function* withProfiles(){
  const project=path.dirname(root);
  let tool,encoder;
  for await(const [name,bytes,usage] of inventory()){
    yield [name,bytes];
    if(!process.argv.includes("--release")||!name.endsWith(".ktx2"))continue;
    if(!tool){
      tool=await import("./release-textures.mjs");
      encoder=tool.findEncoder(project);
      if(!encoder)console.warn("KTX CLI недоступен. Сборка только с резервными KTX2.");
    }
    yield* tool.gpuVariants(project,encoder,name,bytes,name.endsWith("/weights.ktx2")?"mask":usage);
  }
}
const {manifest,releaseVersion}=await publishPayloads(files,withProfiles());
const {contentVersion,assets}=manifest;
const writeManifest=()=>atomicWrite(path.join(output,'manifest.json'), JSON.stringify(manifest,null,2)+'\n');
if(mode==="assets"){
  console.log(native("verify-candidate",JSON.stringify({manifest})).trim());
  await writeManifest();
}

 // Optional release publication after building the client.
if (process.argv.includes('--release')) {
  const descriptor={schema:2,releaseVersion,contentVersion,files,manifest};
  if(process.argv.includes('--l2pack')){
    if(!production||!signingKey)throw Error('L2PACK requires signed production');
    const {compilePacks}=await import('./compile-l2pack.mjs');
    const {validatePackIndex}=await import('../web/l2pack-index.mjs');
    const {validateManifest}=await import('../web/asset-manifest.mjs');
    const temp=await fs.mkdtemp(path.join(path.dirname(output),'l2pack-'));
    try{
      const dir=path.join(temp,'packs');
      const report=await compilePacks(output,dir,{manifest});
      descriptor.transport=validatePackIndex(report,await validateManifest(manifest));
      for(const pack of descriptor.transport.packs){
        const name=pack.sha256+'.l2pack';
        await atomicWrite(path.join(output,'packs',name),await fs.readFile(path.join(dir,name)));
      }
    }finally{await fs.rm(temp,{recursive:true,force:true});}
  }
  if(production){
    const {productionBootstrapFiles,packBootstrapFiles,productionTrustBytes}=await import('./production-policy.mjs');
    const {createPublicKey}=await import('node:crypto');
    const key=createPublicKey(signingKey).export({format:'der',type:'spki'});
    descriptor.bootstrap=[];
    for(const name of [...productionBootstrapFiles,...(descriptor.transport?packBootstrapFiles:[])]){
      const bytes=name==='release-trust.mjs'?productionTrustBytes(key):await fs.readFile(path.join(root,'../web',name));
      descriptor.bootstrap.push({name,bytes:bytes.length,sha256:hash(bytes)});
    }
  }
  let old;
  try {old=JSON.parse(await fs.readFile(path.join(output,'release.json'),'utf8'));}
  catch(error){if(error.code!=='ENOENT')throw error;}
  const previous=old?.releaseVersion===releaseVersion ? old.previous : old;
  if (previous?.schema===2) {
    const {schema,releaseVersion,contentVersion,files,manifest}=previous;
    descriptor.previous={schema,releaseVersion,contentVersion,files,manifest};
  }
  console.log(native("verify-candidate",JSON.stringify(descriptor)).trim());
  let envelope;
  if(signingKey){
    const {signRelease}=await import('./release-signature.mjs');
    const issuedAt=Date.now();
    envelope=signRelease({...descriptor,sequence,issuedAt,expiresAt:issuedAt+30*86400000},signingKey);

  }
  await writeManifest();
  await atomicWrite(path.join(output,'release.json'),JSON.stringify(descriptor,null,2)+'\n');
  // The signed descriptor is the production visibility boundary.
  if(envelope)await atomicWrite(path.join(output,'release.signed.json'),JSON.stringify(envelope)+'\n');
  console.log('Published client release',releaseVersion);
}

console.log('Published', assets.length, 'assets; version', contentVersion);
} finally {
  if(publicationLock){
    await publicationLock.close();
    await fs.unlink(lockPath);
  }
}
