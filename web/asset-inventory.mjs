import {tryExclusiveStorage} from './asset-session.mjs';
import {openRelease} from './client-release.mjs';
const digest=/^[0-9a-f]{64}$/;
export async function scanInventory(root, retained=null) {
  const result={assets:null,engine:null,complete:true};
  for (const [key,name] of [['assets','l2-assets-v1'],['engine','l2-engine-v1']]) {
    const summary={files:0,bytes:0,errors:0,...(retained?{outsideReleaseFiles:0,outsideReleaseBytes:0}:{})};
    result[key]=summary;
    try {
      const dir=await root.getDirectoryHandle(name);
      for await (const [filename,handle] of dir.entries()) {
        if (handle.kind!=='file' || !digest.test(filename)) continue;
        try {
          const file=await handle.getFile();
          summary.files++;summary.bytes+=file.size;
          if (retained && !retained[key].has(filename)) {
            summary.outsideReleaseFiles++;summary.outsideReleaseBytes+=file.size;
          }
        } catch {summary.errors++;result.complete=false;}
      }
    } catch(error) {
      if (error.name!=='NotFoundError') {summary.errors++;result.complete=false;}
    }
  }
  return result;
}
export async function readInventory() {
  return scanInventory(await navigator.storage.getDirectory());
}

export async function previewMaintenance() {
  const release=await openRelease({includePrevious:true});
  const retained={
    assets:new Set(release.manifest.assets.map(r=>r.sha256)),
    engine:new Set(release.files.map(r=>r.sha256))
  };
  if (release.previous) {
    for (const r of release.previous.manifest.assets) retained.assets.add(r.sha256);
    for (const r of release.previous.files) retained.engine.add(r.sha256);
  }
  const inventory=await scanInventory(await navigator.storage.getDirectory(),retained);
  return {contentVersion:release.manifest.contentVersion,engineUrl:release.engineUrl,previousContentVersion:release.previous?.manifest.contentVersion??null,previousEngineUrl:release.previous?.engineUrl??null,inventory,advisoryOnly:true};
}

export async function exclusiveMaintenancePreview() {
  return tryExclusiveStorage(previewMaintenance);
}
