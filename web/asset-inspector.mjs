import {storageStatus} from './asset-capabilities.mjs';
export function assetInspector(panel) {
  panel.innerHTML='<h3>Asset Manager</h3><div class="buttons"><button>Refresh</button><button disabled>Export JSON</button></div><pre></pre><small>Session counters; storage usage covers the entire origin. Engine traffic is not included.</small>';
  const [refresh,save]=panel.querySelectorAll('button');
  const output=panel.querySelector('pre');
  let report,busy=false;
  const mib=n=>Number.isFinite(n)?(n/1048576).toFixed(2)+' MiB':'—';
  async function update() {
    if (busy || panel.hidden || !panel.getClientRects().length || document.hidden) return;
    busy=true;refresh.disabled=true;
    try {
      const manager=globalThis.l2AssetManager;
      const status=manager?await manager.status():null;
      const storage=await storageStatus();
      report={schema:1,timestamp:new Date().toISOString(),status,storage};
      const requests=status?status.hits+status.misses:0;
      output.textContent=[
        'Mode: '+(status?.mode??'disabled'),
        'Version: '+(status?.version??'—'),
        'Assets: '+(status?.assets??'—')+' · OPFS: '+(status?.opfs??'—'),
        'Hits / misses: '+(status?.hits??'—')+' / '+(status?.misses??'—')+' · hit rate: '+(requests?(100*status.hits/requests).toFixed(1)+'%':'—'),
        'HTTP payload: '+mib(status?.networkBytes)+' · OPFS read: '+mib(status?.cacheBytesRead)+' · written: '+mib(status?.cacheBytesWritten),
        'Queue: '+(status?.scheduler?.queued??'—')+' · active: '+(status?.scheduler?.active??'—')+' · payload: '+mib(status?.scheduler?.activeBytes)+' / '+mib(status?.scheduler?.budget),
        'Storage errors: '+(status?.storageErrors??'—')+' · quota errors: '+(status?.quotaErrors??'—')+' · recoveries: '+(status?.recoveries??'—'),
        'Origin usage / quota: '+mib(storage.usage)+' / '+mib(storage.quota)+' · persisted: '+(storage.persisted??'—')
      ].join('\n');
      save.disabled=false;
    } catch(error) {
      report=null;save.disabled=true;output.textContent='Diagnostics error: '+error.message;
    } finally {busy=false;refresh.disabled=false;}
  }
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
