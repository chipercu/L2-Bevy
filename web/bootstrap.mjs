import {installModuleIntegrity,requireModuleIntegritySupport} from './release-module-integrity.mjs';
import {startupPolicy} from './startup-policy.mjs';
import * as trust from './release-trust.mjs';
const {releaseTrustKey,productionMode,localMode}=trust;
import { openRelease } from "./client-release.mjs";
import { launchInstaller } from "./client-launcher.mjs";

const boot = document.getElementById("boot");
import { installAssetFetch } from "./asset-fetch.mjs";
import { openAssetManager } from "./asset-manager.mjs";
import { startupMark } from "./startup.mjs";

try {
  if (!navigator.gpu) {
    throw new Error("WebGPU недоступен в этом браузере");
  }
  let engineUrl = "./pkg/l2_bevy.js";
  let engine = null;
  let releaseFiles = [];
  const scoped=/^\/client\/([1-9][0-9]*)\//.exec(location.pathname);
  const expectedSequence=productionMode&&scoped?Number(scoped[1]):null;
  const policy=startupPolicy(location.search,releaseTrustKey,productionMode,localMode);
  if (policy.launcher) {
    const release = policy.release ? await openRelease({publicKey:releaseTrustKey,expectedSequence,descriptorUrl:productionMode?new URL('./assets/distribution/release.signed.json',import.meta.url):null}) : null;
    const installed = await launchInstaller(release);
    globalThis.l2AssetManager = installed.manager;
    engine = installed.engine;
    if (release) {
      globalThis.l2HasEnvironment=["sky.ktx2","lights.l2e"].every(f=>release.manifest.assets.some(a=>a.path==="world/environment/"+f));
      globalThis.l2HasStatic=release.manifest.assets.some(asset=>asset.path==="world/static.l2s");
      globalThis.l2HasBsp=release.manifest.assets.some(asset=>asset.path==="world/regions/17_22/bsp/scene.l2b");
      engineUrl=release.engineUrl;releaseFiles=release.files;}
    installAssetFetch(globalThis.l2AssetManager);
  } else if (policy.cache) {
    try {
      startupMark("asset_manifest_start");
      globalThis.l2AssetManager = await openAssetManager();
      console.info("[asset-manager]", await globalThis.l2AssetManager.status());
      installAssetFetch(globalThis.l2AssetManager);
      startupMark("asset_manifest_ready");
    } catch (error) {
      console.warn("[asset-manager] experimental cache unavailable", error);
    }
  }
  startupMark("editor_start");
  if(policy.editor){
    globalThis.l2HasEnvironment=await fetch("/bsp-local/environment").then(r=>r.ok?r.json():false).catch(()=>false);
    const {mountEditor}=await import("./editor.mjs");
    mountEditor();
  } else {
    // Bevy requires the same canvas selector even without the editor shell.
    const canvas=document.createElement('canvas');
    canvas.id='scene-canvas';
    document.body.append(canvas);
  }
  if(!(document.getElementById('scene-canvas') instanceof HTMLCanvasElement))throw Error('Missing scene canvas before WASM initialization');
  startupMark("editor_mounted");
  startupMark("wasm_init_start");
  if(policy.release && !engine) throw Error("Release engine missing");
  if (engine) {
    // Keep a hierarchical module URL for wasm-bindgen relative imports.
    if(releaseTrustKey!==null){
      await requireModuleIntegritySupport();
      installModuleIntegrity(releaseFiles,engineUrl);
    }
    let init;
    try {({default:init}=await import(engineUrl));}
    catch(error){
      const failures=[];
      for(const file of releaseFiles.filter(file=>file.name.endsWith('.js'))){
        const url=new URL(file.name,new URL(engineUrl,location.href));
        try {
          const response=await fetch(url,{method:'HEAD',cache:'no-store'});
          if(!response.ok || !/javascript|ecmascript/i.test(response.headers.get('content-type')||'')) failures.push(file.name+' HTTP '+response.status+' '+(response.headers.get('content-type')||''));
        } catch(e){failures.push(file.name+': '+e.message);}
      }
      console.error('[release] module import failed',error,failures);
      throw Error('Не удалось запустить модуль релиза. Повторно опубликуйте клиент: .local/editor-tools/l2-build.exe publish release. '+(failures.join('; ')||'Проверьте импорты snippets в Network.'),{cause:error});
    }
    await init({module_or_path:engine.wasm});
    engine = null;
  } else {
    const {default:init} = await import(engineUrl);
    await init();
  }
  startupMark("wasm_init_returned");
  boot.remove();
} catch (err) {
  console.error(err);
  globalThis.l2AssetManager?.close();
  boot.textContent = "ошибка: " + (err && err.message ? err.message : String(err));
  const retry=document.createElement("button");
  retry.textContent="Повторить";
  retry.onclick=()=>productionMode?location.assign('/'+location.search):location.reload();
  boot.append(" ",retry);
}
