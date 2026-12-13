const marks = {};
export function startupMark(name) {
  if (!(name in marks)) marks[name] = performance.now();
}
export function startupPanel(panel) {
  panel.innerHTML = '<h3>Startup Profiler</h3><button>Export startup JSON</button><pre></pre>';
  const report = () => ({
    schema: 1, timestamp: new Date().toISOString(), browser: navigator.userAgent,
    marks_ms: {...marks},
    navigation: performance.getEntriesByType('navigation').map(e => ({type:e.type, duration:e.duration})),
    resources: performance.getEntriesByType('resource').filter(e => { const p = new URL(e.name).pathname; return p.endsWith('.wasm') || p.startsWith('/assets/'); }).map(e => ({
      path: new URL(e.name).pathname, start_ms:e.startTime, duration_ms:e.duration,
      transfer_bytes:e.transferSize, encoded_bytes:e.encodedBodySize, decoded_bytes:e.decodedBodySize
    }))
  });
  const refresh = () => {
    if(panel.hidden) return;
    const r=report(), wasm=r.resources.find(e=>e.path.endsWith('.wasm'));
    panel.querySelector('pre').textContent = Object.entries(r.marks_ms).map(([k,v])=>k+': '+v.toFixed(1)+' ms').join('\n')
      + (wasm ? '\nWASM request: '+wasm.duration_ms.toFixed(1)+' ms\nWASM decoded: '+(wasm.decoded_bytes/1048576).toFixed(2)+' MiB\nWASM transferred: '+(wasm.transfer_bytes/1048576).toFixed(2)+' MiB' : '\nWASM timing pending');
  };
  panel.querySelector('button').onclick=()=>{
    const url=URL.createObjectURL(new Blob([JSON.stringify(report(),null,2)],{type:'application/json'}));
    const a=document.createElement('a');a.href=url;a.download='startup-latest.json';a.click();setTimeout(()=>URL.revokeObjectURL(url),1000);
  };
  window.addEventListener('l2-editor',e=>{
    if(e.detail.channel==='metrics') startupMark('first_terrain_metrics');
    if(e.detail.channel==='streaming' && /· Stable(?:\s|$)/.test(e.detail.value)) startupMark('first_residency_stable');
  });
  setInterval(refresh,500);
}
