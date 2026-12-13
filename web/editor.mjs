export function mountEditor() {
  const root = document.createElement("aside");
  root.id = "l2-editor";
  root.innerHTML = `
    <header><strong>L2 World Editor</strong><button id="editor-hide">×</button></header>
    <nav><button data-tab="performance">Performance</button><button data-tab="terrain">Terrain</button><button data-tab="streaming">Streaming</button></nav>
    <section data-panel="performance">
      <div class="metrics"><strong id="fps">— FPS</strong><span id="frame">— ms</span></div>
      <canvas id="frame-chart" width="300" height="70"></canvas>
      <h3>Benchmark</h3><div id="bench-status">Waiting for terrain</div>
      <progress id="bench-progress" max="100" value="0"></progress>
      <div class="buttons"><button data-command="overview">Overview (B)</button><button data-command="seam">Seam (N)</button><button data-command="cancel">Stop</button></div>
      <pre id="bench-report"></pre><button id="bench-save" disabled>Export latest JSON</button>
    </section>
    <section data-panel="terrain" hidden>
      <h3>Diagnostics</h3>
      <div class="buttons"><button data-command="colors">Colors</button><button data-command="yaw">Yaw</button><button data-command="holes">Hidden quads</button><button data-command="borders">Borders</button><button data-command="stitch">Seams</button><button data-command="masks">Masks</button><button data-command="blend">Blend mode</button><button data-command="reset">Reset camera</button></div>
      <p id="camera"></p><p id="ground"></p>
    </section>
    <section data-panel="streaming" hidden><h3>Terrain patches</h3><strong id="patches">—</strong><p id="culling"></p><button data-command="culling">Toggle distance culling</button><p>Visibility only; meshes remain resident.</p></section>
  `;
  const style = document.createElement("style");
  style.textContent = `
    #l2-editor{position:fixed;top:12px;right:12px;width:min(340px,calc(100vw - 24px));max-height:calc(100vh - 24px);overflow:auto;z-index:1000;background:#171d26f5;color:#e5eaf2;border:1px solid #465365;border-radius:8px;font:13px/1.5 system-ui;box-shadow:0 6px 24px #0005}
    #l2-editor header,#l2-editor nav,#l2-editor section{padding:10px 12px}
    #l2-editor header{display:flex;justify-content:space-between;align-items:center;background:#252e3b}
    #l2-editor nav,.buttons{display:flex;gap:6px;flex-wrap:wrap}
    #l2-editor button,#editor-open{background:#303d50;color:#eef3fa;border:1px solid #53637a;border-radius:4px;padding:5px 9px;cursor:pointer;font:inherit}
    #l2-editor button:disabled{opacity:.45;cursor:default}
    #l2-editor button[data-on="true"],#l2-editor button[aria-selected="true"]{background:#285b69}
    #l2-editor h3{font-size:13px;margin:12px 0 6px}
    #l2-editor .metrics{display:flex;justify-content:space-between;align-items:center}
    #fps{font-size:24px;color:#a6e2bb}
    #l2-editor canvas{width:100%;height:70px;background:#111720}
    #l2-editor progress{width:100%;accent-color:#70a9d8}
    #l2-editor pre{white-space:pre-wrap;overflow-wrap:anywhere;font:11px/1.5 monospace}
    #editor-open{position:fixed;right:12px;top:12px;z-index:1000}
    #l2-editor [hidden],#editor-open[hidden],#l2-editor[hidden]{display:none!important}
  `;
  document.head.append(style);
  document.body.append(root);
  const open = document.createElement("button");
  open.id = "editor-open"; open.textContent = "Editor"; open.hidden = true;
  document.body.append(open);
  const get = id => root.querySelector("#" + id);
  const toggle = () => { root.hidden = !root.hidden; open.hidden = !root.hidden; };
  get("editor-hide").onclick = toggle; open.onclick = toggle;
  window.addEventListener("keydown", e => { if(e.code === "F2" && !e.repeat){e.preventDefault();toggle();} });
  root.addEventListener("pointerdown", e => e.stopPropagation());
  root.addEventListener("pointerup", e => e.stopPropagation());
  root.addEventListener("wheel", e => e.stopPropagation());
  root.addEventListener("contextmenu", e => e.preventDefault());
  const tabs = [...root.querySelectorAll("[data-tab]")];
  const select = name => {
    for(const t of tabs) t.setAttribute("aria-selected", String(t.dataset.tab === name));
    for(const p of root.querySelectorAll("[data-panel]")) p.hidden = p.dataset.panel !== name;
  };
  tabs.forEach(t => t.onclick = () => select(t.dataset.tab)); select("performance");
  globalThis.l2EditorCommands = [];
  for(const b of root.querySelectorAll("[data-command]")) b.onclick = () => {
    if(globalThis.l2EditorCommands.length < 8) globalThis.l2EditorCommands.push(b.dataset.command);
    b.blur();
  };
  const results = {overview:null,seam:null};
  for(const kind of Object.keys(results)) {
    try { const r = JSON.parse(localStorage.getItem("l2-editor-bench-v2-"+kind)); if(r && Array.isArray(r.report)) results[kind]=r; } catch {}
  }
  const save = get("bench-save");
  const refresh = () => save.disabled = !Object.values(results).some(Boolean);
  refresh();
  save.onclick = () => {
    const url = URL.createObjectURL(new Blob([JSON.stringify({schema:2,...results},null,2)+"\n"],{type:"application/json"}));
    const a=document.createElement("a"); a.href=url; a.download="benchmark-latest.json"; a.click(); setTimeout(()=>URL.revokeObjectURL(url),1000);
  };
  const samples = [];
  const chart = get("frame-chart"), ctx = chart.getContext("2d");
  window.addEventListener("l2-editor", ({detail:{channel,value}}) => {
    if(channel === "overview" || channel === "seam") {
      results[channel]={timestamp:new Date().toISOString(),browser:navigator.userAgent,report:value.split("\n")};
      try {localStorage.setItem("l2-editor-bench-v2-"+channel,JSON.stringify(results[channel]));} catch {}
      refresh(); return;
    }
    if(root.hidden) return;
    if(channel === "status") {
      get("bench-status").textContent=value.replace(/\[[#-]+\]\s*/,"");
      get("bench-progress").value=Number(value.match(/(\d+)%/)?.[1]||0);
      const running=value.includes("BENCHMARK RUNNING");
      for(const b of root.querySelectorAll("[data-command]")) b.disabled=running ? b.dataset.command!=="cancel" : b.dataset.command==="cancel";
    } else if(channel === "report") get("bench-report").textContent=value;
    else if(channel === "metrics") {
      const [fps,ms,on,total,culling,camera,ground,...flags]=value.split("|");
      get("fps").textContent=fps+" FPS";get("frame").textContent=ms+" ms";
      get("patches").textContent=on+" / "+total;get("culling").textContent="Distance culling: "+culling;
      get("camera").textContent="Camera: "+camera;get("ground").textContent="Ground: "+ground;
      ["colors","yaw","holes","borders","stitch"].forEach((key,i)=>root.querySelector('[data-command="'+key+'"]').dataset.on=flags[i]);
      root.querySelector('[data-command="culling"]').dataset.on=culling;
      samples.push(Number(ms));if(samples.length>120)samples.shift();
      if(ctx && !chart.closest("[hidden]")) {
        ctx.clearRect(0,0,300,70);ctx.strokeStyle="#79b8df";ctx.beginPath();
        samples.forEach((v,i)=>{const x=i*300/119,y=70-Math.min(70,v*70/50);if(i===0)ctx.moveTo(x,y);else ctx.lineTo(x,y);});ctx.stroke();
      }
    }
  });
}
