import {readInventory,previewMaintenance,exclusiveMaintenancePreview} from './asset-inventory.mjs';
import {storageStatus,requestPersistence} from './asset-capabilities.mjs';
export function assetInspector(panel) {
  panel.innerHTML='<h3>Asset Manager</h3><div class="buttons"><button>Refresh</button><button disabled>Export JSON</button><button>Scan storage</button><button>Request persistence</button><button>Cleanup preview</button><button>Maintenance check</button></div><pre></pre><pre data-inventory></pre><small>Session counters; storage usage covers the entire origin. Engine traffic is not included.</small>';
  const [refresh,save,scan,persist,preview,check]=panel.querySelectorAll('button');
  const output=panel.querySelector('pre');
  let report,busy=false,inventory=null,maintenance=null,gate=null;
  const inventoryOutput=panel.querySelector('[data-inventory]');
  const mib=n=>Number.isFinite(n)?(n/1048576).toFixed(2)+' MiB':'—';
  async function update() {
    if (busy || panel.hidden || !panel.getClientRects().length || document.hidden) return;
    busy=true;refresh.disabled=true;
    try {
      const manager=globalThis.l2AssetManager;
      const status=manager?await manager.status():null;
      const storage=await storageStatus();
      report={schema:1,timestamp:new Date().toISOString(),status,storage,inventory,maintenance,gate};
      const requests=status?status.hits+status.misses:0;
      output.textContent=[
        'Mode: '+(status?.mode??'disabled')+' · storage session lock: '+(status?.storageProtected??'—'),
        'Version: '+(status?.version??'—'),
        'Assets: '+(status?.assets??'—')+' · OPFS: '+(status?.opfs??'—'),
        'Hits / misses: '+(status?.hits??'—')+' / '+(status?.misses??'—')+' · hit rate: '+(requests?(100*status.hits/requests).toFixed(1)+'%':'—'),
        'HTTP payload: '+mib(status?.networkBytes)+' · OPFS read: '+mib(status?.cacheBytesRead)+' · written: '+mib(status?.cacheBytesWritten),
        'Queue: '+(status?.scheduler?.queued??'—')+' · active: '+(status?.scheduler?.active??'—')+' · payload: '+mib(status?.scheduler?.activeBytes)+' / '+mib(status?.scheduler?.budget),
        'Queue timeouts: '+(status?.scheduler?.queueTimeouts??'—')+' · HTTP timeouts: '+(status?.httpTimeouts??'—'),
        'Storage errors: '+(status?.storageErrors??'—')+' · quota errors: '+(status?.quotaErrors??'—')+' · recoveries: '+(status?.recoveries??'—'),
        'Origin usage / quota: '+mib(storage.usage)+' / '+mib(storage.quota)+' · persisted: '+(storage.persisted??'—')
      ].join('\n');
      save.disabled=false;
    } catch(error) {
      report=null;save.disabled=true;output.textContent='Diagnostics error: '+error.message;
    } finally {busy=false;refresh.disabled=false;}
  }
  scan.onclick=async()=>{
    scan.disabled=true;preview.disabled=true;
    inventoryOutput.textContent='Scanning…';
    try {
      inventory=await readInventory();
      inventoryOutput.textContent=[
        'Cached asset blobs: '+inventory.assets.files+' · '+mib(inventory.assets.bytes),
        'Cached engine blobs: '+inventory.engine.files+' · '+mib(inventory.engine.bytes),
        'Scan complete: '+inventory.complete+' · sizes only, not integrity verified'
      ].join('\n');
    } catch(error){inventory=null;inventoryOutput.textContent='Scan failed: '+error.message;}
    finally {scan.disabled=false;preview.disabled=false;if(report)report.inventory=inventory;}
  };
  preview.onclick=async()=>{
    preview.disabled=true;scan.disabled=true;
    inventoryOutput.textContent='Analyzing retained published releases…';
    try {
      maintenance=await previewMaintenance();
      const {assets,engine,complete}=maintenance.inventory;
      inventoryOutput.textContent=[
        'Published content: '+maintenance.contentVersion,
        'Previous content: '+(maintenance.previousContentVersion??'none'),
        'Outside retained releases — assets: '+assets.outsideReleaseFiles+' · '+mib(assets.outsideReleaseBytes),
        'Outside retained releases — engine: '+engine.outsideReleaseFiles+' · '+mib(engine.outsideReleaseBytes),
        'Scan complete: '+complete,
        'Advisory only: older or active sessions may still need these files. Nothing deleted.'
      ].join('\n');
    } catch(error){maintenance=null;inventoryOutput.textContent='Preview failed: '+error.message;}
    finally {preview.disabled=false;scan.disabled=false;if(report)report.maintenance=maintenance;}
  };
  check.onclick=async()=>{
    check.disabled=true;
    try {
      gate=await exclusiveMaintenancePreview();
      inventoryOutput.textContent=gate.state==='busy'?'Maintenance blocked: active protected session. Close cached client tabs and use normal mode.':
        gate.state==='unsupported'?'Maintenance blocked: Web Locks unavailable.':
        'Exclusive dry run completed. Nothing deleted. See exported JSON for details.';
    } catch(error){gate=null;inventoryOutput.textContent='Maintenance check failed: '+error.message;}
    finally {check.disabled=false;if(report)report.gate=gate;}
  };
  persist.onclick=async()=>{
    persist.disabled=true;
    try {persist.textContent=await requestPersistence()?'Persistence granted':'Persistence not granted';}
    finally {persist.disabled=false;update();}
  };
  refresh.onclick=update;
  save.onclick=()=>{
    if (!report) return;
    const url=URL.createObjectURL(new Blob([JSON.stringify(report,null,2)],{type:'application/json'}));
    const a=document.createElement('a');a.href=url;a.download='asset-manager-latest.json';a.click();
    setTimeout(()=>URL.revokeObjectURL(url),1000);
  };
  const timer=setInterval(()=>{if (!panel.isConnected) {clearInterval(timer);return;} update();},1000);
  return update;
}
