import { assetInspector } from "./asset-inspector.mjs";
import { mountBspEdit } from "./bsp-edit.mjs";
import { mountCompiler } from "./asset-compiler.mjs";
import { mountStaticMesh } from "./static-mesh.mjs";
import { startupPanel } from "./startup.mjs";
import { streamingInspector } from "./streaming.mjs";
import { mountViewport } from "./layout.mjs";

export function mountEditor() {
  const root = document.createElement("aside");
  root.id = "l2-editor";
  root.innerHTML = `
    <header><strong>L2 World Editor</strong><button id="editor-hide">×</button></header>
    <nav><button data-tab="performance">Performance</button><button data-tab="terrain">Terrain</button><button data-tab="streaming">Streaming</button></nav>
    <section data-panel="performance">
      <div class="metrics"><strong id="fps">— FPS</strong><span id="frame">— ms</span></div>
      <canvas id="frame-chart" aria-label="Frame time history in milliseconds"></canvas>
      <div class="bench-heading"><h3>Benchmark</h3><button id="bench-save" disabled>Export JSON</button></div><div id="bench-status">Waiting for terrain</div>
      <progress id="bench-progress" max="100" value="0"></progress>
      <div class="buttons"><button data-command="overview">Overview (B)</button><button data-command="seam">Seam (N)</button><button data-command="cancel">Stop</button></div>
      <pre id="bench-report"></pre>
    </section>
    <section data-panel="terrain" hidden>
      <h3>Diagnostics</h3>
      <div class="buttons"><button data-command="colors">Colors</button><button data-command="yaw">Yaw</button><button data-command="holes">Hidden quads</button><button data-command="borders">Borders</button><button data-command="stitch">Seams</button><button data-command="masks">Masks</button><button data-command="blend">Blend: Ordered</button><button data-command="reset">Reset camera</button></div>
      <p id="camera"></p><p id="ground"></p>
    </section>
    <section data-panel="streaming" hidden>
      <h3>Resident terrain</h3><strong id="patches">—</strong><p id="culling"></p>
      <div class="buttons"><button data-command="culling">Streaming (F10)</button><button data-command="lod">Auto LOD (L)</button><button data-command="gpu">GPU height (G)</button></div>
      <pre></pre><output></output><div class="chunk-maps"></div><h3>BSP diagnostics</h3><div class="buttons"><button data-command="bsp-visual">Visual BSP (F2)</button><button data-command="bsp-split">Split positions (I)</button><button data-command="bsp-ray">Probe ray (P)</button><button data-command="bsp-walker">Test walker (K)</button><button data-command="bsp-surface">Surface group (U)</button><button data-command="bsp-sheets" aria-pressed="false">Sheet colors (H)</button></div>
      <p id="bsp-sheets-status" hidden></p>
      <div id="bsp-sheet-key" hidden>
        <span style="color:#00e5ff">■</span> ZonePortal · <span style="color:#ff3864">■</span> AntiPortal ·
        <span style="color:#c379ff">■</span> WaterAntiportal · <span style="color:#3060ff">■</span> WaterShader01 ·
        <span style="color:#ffdf42">■</span> Cloud_Final · <span style="color:#ff9030">■</span> interior_A_d_wall
      </div>
      <div class="zone-box">
        <h3>Zone Inspector · Model400</h3>
        <button data-command="zone-toggle" aria-pressed="false">Zone view (Z)</button>
        <p id="zone-report" role="status">Off</p>
        <div id="zone-tools" hidden>
          <div class="buttons">
            <button data-command="zone-prev">Previous [</button>
            <button data-command="zone-next">Next ]</button>
            <button data-command="zone-camera">Use camera (M)</button>
            <button data-command="zone-mode">Filter (X)</button>
            <button data-command="zone-portals" aria-pressed="false">Portals (V)</button>
          </div>
          <small>Filter cycles all → selected → selected + neighbors. Diagnostic geometry only.</small>
        </div>
      </div>
      <p id="bsp-split-status">Off</p><p id="bsp-canonical-status">Diagnostic collision disabled</p><p id="bsp-ray-status"></p><h3>BSP residency</h3><div class="buttons"><button data-command="bsp-preview">Preview (F11)</button><button data-command="bsp-stream">Chunks (F12)</button><button data-command="bsp-stream-walker">Streaming walker (J)</button></div><p id="bsp-preview-status">Disabled</p><p id="bsp-stream-status">Disabled</p>
      <p>· Unloaded · R Requested · L Loading · C CPU ready · F Failed · L0–L3 Resident</p>
      <small>Mesh payload estimates exclude heightfields, source normals, seams, textures and driver overhead.</small>
    </section>
  `;
  const header = root.querySelector("header");
  header.insertAdjacentHTML("beforeend", '<span class="editor-title">Scene workspace</span>');
  const nav = root.querySelector("nav");
  nav.querySelector('[data-tab="performance"]').remove();
  const left = document.createElement("aside");
  left.className = "outliner";
  left.innerHTML = '<h3>Инструменты</h3>';
  const right = document.createElement("aside");
  right.className = "inspector";
  right.innerHTML = "<h3>Свойства</h3>";
  right.append(root.querySelector('[data-panel="terrain"]'), root.querySelector('[data-panel="streaming"]'));
  nav.insertAdjacentHTML("beforeend", '<button data-tab="bsp-edit">BSP</button>');
  const bspPanel = document.createElement("section");
  bspPanel.dataset.panel = "bsp-edit";
  right.append(bspPanel);
  left.append(nav);
  const bspTools = document.createElement("div");
  bspTools.className = "bsp-tools";
  left.append(bspTools);
  const meshTools=document.createElement("div");
  meshTools.className="mesh-tools";
  const meshPanel=document.createElement("section");
  meshPanel.dataset.panel="static-mesh";
  right.append(meshPanel);
  left.append(meshTools);
  nav.insertAdjacentHTML("beforeend",'<button data-tab="static-mesh">Static Mesh</button>');
  left.insertAdjacentHTML("beforeend",'<details class="world-tree"><summary>Мир</summary><p>17_22 · Terrain + BSP</p><p>17_23 · Terrain</p></details>');
  const bottom = document.createElement("aside");
  bottom.className = "editor-bottom";
  bottom.innerHTML = '<nav><button data-bottom="assets">Content Browser</button><button data-bottom="performance">Performance</button><button data-bottom="compiler">Asset Compiler</button><button data-bottom="startup">Startup</button><button data-bottom="manager">Asset Manager</button></nav><section id="asset-browser"><strong>Assets / World / Regions</strong><p>17_22 / height.bin</p><p>17_23 / height.bin</p><small>Reference asset paths. Registry and previews pending.</small></section>';
  const compiler = document.createElement("section");
  compiler.hidden = true;
  const refreshCompiler=mountCompiler(compiler);
  bottom.append(compiler);
  const startup = document.createElement("section");
  startup.hidden = true;
  bottom.append(startup);
  startupPanel(startup);
  const managerPanel = document.createElement("section");
  managerPanel.hidden = true;
  bottom.append(managerPanel);
  const refreshManager = assetInspector(managerPanel);
  bottom.append(root.querySelector('[data-panel="performance"]'));
  root.append(left,right,bottom);
  const bottomTabs = [...bottom.querySelectorAll("[data-bottom]")];
  const chooseBottom = name => {
    bottomTabs.forEach(b => b.setAttribute("aria-selected", String(b.dataset.bottom === name)));
    compiler.hidden = name !== "compiler";
    if(!compiler.hidden)refreshCompiler();
    startup.hidden = name !== "startup";
    managerPanel.hidden = name !== "manager";
    if (!managerPanel.hidden) refreshManager();
    bottom.querySelector("#asset-browser").hidden = name !== "assets";
    bottom.querySelector('[data-panel="performance"]').hidden = name !== "performance";
  };
  bottomTabs.forEach(b => b.onclick = () => chooseBottom(b.dataset.bottom));
  chooseBottom("performance");
  const style = document.createElement("style");
  style.textContent = `
    #l2-editor{position:fixed;inset:0;display:grid;grid-template-columns:var(--left) var(--left-gap) minmax(0,1fr) var(--right-gap) var(--right);grid-template-rows:44px minmax(0,1fr) var(--bottom-gap) var(--bottom);z-index:1000;color:#e5eaf2;font:13px/1.5 system-ui}
    #l2-editor > *{pointer-events:auto;background:#24272c;border:1px solid #42464d;min-height:0;overflow:auto;scrollbar-width:thin;scrollbar-color:#516074 #20252c}
    #l2-editor > header{grid-column:1/-1;grid-row:1}
    #l2-editor .outliner{grid-column:1;grid-row:2;padding:8px}
    #l2-editor .inspector{grid-column:5;grid-row:2}
    #l2-editor .editor-bottom{grid-column:1/-1;grid-row:4}
    #l2-editor details{padding-left:12px} #l2-editor details span{padding-left:12px}
    #l2-editor .inspector > h3{padding:0 12px}
    #l2-editor .editor-bottom section[data-panel="performance"]:not([hidden]){display:grid;grid-template-columns:minmax(0,1fr) minmax(0,1fr);gap:6px 16px;align-items:center}
    #l2-editor .editor-bottom pre{margin:0;grid-column:1/-1}
    #l2-editor .editor-bottom .metrics,#l2-editor #frame-chart{grid-column:1/-1}
    #l2-editor .bench-heading{display:flex;align-items:center;gap:12px}
    #l2-editor .bench-heading h3{margin:0}
    #l2-editor #bench-status{font-size:12px}
    #l2-editor > header{overflow:hidden;padding:4px 10px;justify-content:flex-start}
    #l2-editor .inspector section .buttons{display:grid;grid-template-columns:repeat(2,minmax(0,1fr))}
    #l2-editor .inspector section button{min-width:0;overflow-wrap:anywhere}
    #l2-editor .inspector section p{font-variant-numeric:tabular-nums}
    #l2-editor [data-panel="bsp-edit"] fieldset{min-width:0;margin:12px 0;border:1px solid #52637a;border-radius:6px;background:#151e29}
    #l2-editor .edit-axes{display:grid;grid-template-columns:repeat(3,1fr);gap:6px}
    #l2-editor .edit-axes label{min-width:0}
    #l2-editor .edit-axes input,#l2-editor [data-panel="bsp-edit"] select{width:100%;box-sizing:border-box;color:#fff;background:#202e40;border:1px solid #53637a;padding:6px;border-radius:4px}
    #l2-editor .edit-note,#l2-editor .edit-hit{color:#98deed;overflow-wrap:anywhere}
    #l2-editor [data-edit="move"]{background:#205649}
    #l2-editor .zone-box{margin:12px 0;padding:10px;border:1px solid #39495c;border-radius:6px;background:#111923}
    #l2-editor .zone-box h3{margin:0 0 8px}
    #l2-editor #zone-report{white-space:pre-line;margin:6px 0;color:#c5ddf6}
    #l2-editor .zone-box small{display:block;color:#aabed2;margin-top:8px}
    #l2-editor .zone-box button[aria-pressed=true]{border-color:#72d7e5;background:#204651}
    #l2-editor .compiler-row{display:flex;align-items:center;flex-wrap:wrap;gap:12px;margin-bottom:10px}
    #l2-editor .compiler-row select{max-width:min(50vw,460px);padding:5px;background:#171f29;color:white}
    #l2-editor .compiler-row a{color:#8dcaff}
    #l2-editor .compiler-row strong{color:#9de3bf}
    #l2-editor .compiler-row [data-compile="glb"]{background:#245d65}
    #l2-editor .editor-bottom nav{padding:5px 12px}
    #l2-editor .editor-bottom section{padding:6px 12px}
    #l2-editor #scene{grid-area:2/3;min-width:0;overflow:hidden;border:none;background:#10141c}
    #scene #scene-canvas{display:block;width:100%;height:100%;outline:0}
    #l2-editor #scene{position:relative}
    #l2-editor .bsp-overlay{position:absolute;inset:0;width:100%;height:100%;pointer-events:none;touch-action:none}
    #l2-editor:not([data-section="bsp-edit"]) .bsp-overlay,#l2-editor.game .bsp-overlay{display:none}
    #l2-editor .bsp-overlay [data-axis]{pointer-events:all;cursor:grab}
    #l2-editor .bsp-overlay [data-axis] circle[fill="none"]{pointer-events:stroke}
    #l2-editor .bsp-overlay [data-axis]:hover{filter:brightness(1.45)}
    #l2-editor .bsp-overlay:active [data-axis]{cursor:grabbing}
    #l2-editor .mesh-markers{position:absolute;inset:0;width:100%;height:100%;pointer-events:none}
    #l2-editor:not([data-section="static-mesh"]) .mesh-markers,#l2-editor.game .mesh-markers{display:none}
    #l2-editor .mesh-tools{margin-top:12px;border-top:1px solid #39424e}
    #l2-editor .mesh-tools label{display:block;color:#aab8cc;font-size:12px;margin-top:10px}
    #l2-editor .mesh-tools :is(select,input){display:block;width:100%;min-width:0;box-sizing:border-box;color:#fff;background:#17202c;border:1px solid #435267;padding:6px;border-radius:4px;margin-top:4px}
    #l2-editor .mesh-tools small,#l2-editor [data-panel="static-mesh"] small{display:block;color:#adbed1;line-height:1.45;margin:8px 0}
    #l2-editor .mesh-list{max-height:260px;overflow:auto;display:grid;gap:2px}
    #l2-editor .mesh-list button{display:flex;align-items:center;gap:6px;text-align:left;min-width:0;background:#293442;border:1px solid transparent}
    #l2-editor .mesh-list span{white-space:nowrap;overflow:hidden;text-overflow:ellipsis}
    #l2-editor .mesh-list button[aria-pressed="true"]{background:#214567;border-color:#6ba5d7}
    #l2-editor .mesh-details{overflow-wrap:anywhere;white-space:pre-line;color:#d1deed;font-variant-numeric:tabular-nums;line-height:1.55}
    #l2-editor .mesh-name{color:#ffcc83;font-weight:600;overflow-wrap:anywhere}
    #l2-editor .mesh-packages{padding-left:14px;overflow-wrap:anywhere;font-size:12px;color:#efc799}
    #l2-editor.game{display:block}
    #l2-editor.game > :not(#scene){display:none}
    #l2-editor.game #scene{width:100%;height:100%}
    #l2-editor .grip{cursor:col-resize;touch-action:none;border:none;background:#14181e;user-select:none}
    #l2-editor .grip:hover,#l2-editor .grip:focus{background:#70a9d8}
    #l2-editor .left{grid-area:2/2} #l2-editor .right{grid-area:2/4}
    #l2-editor .bottom{grid-row:3;grid-column:1/-1;cursor:row-resize}
    #l2-editor > header{padding:4px 10px;gap:6px;white-space:nowrap;justify-content:start}
    #l2-editor header span:last-child{margin-left:auto;color:#a6e2bb}
    #l2-editor button[aria-expanded=true]{border-color:#70a9d8}
    @media(max-width:900px){#l2-editor header span,#l2-editor header strong{display:none}}
    #l2-editor header,#l2-editor nav,#l2-editor section{padding:10px 12px}
    #l2-editor header{display:flex;justify-content:space-between;align-items:center;background:#252e3b}
    #l2-editor nav,.buttons{display:flex;gap:6px;flex-wrap:wrap}
    #l2-editor button,#editor-open{background:#303d50;color:#eef3fa;border:1px solid #53637a;border-radius:4px;padding:5px 9px;cursor:pointer;font:inherit}
    #l2-editor button:disabled{opacity:.45;cursor:default}
    #l2-editor button[data-on="true"],#l2-editor button[aria-selected="true"]{background:#285b69}
    #l2-editor .chunk-grid{display:grid;grid-template-columns:repeat(4,1fr);gap:3px}
    #l2-editor .chunk-grid button{padding:5px 0;font:12px monospace;background:#574325}
    #l2-editor button[data-state=Resident]{background:#205649}
    #l2-editor button[data-state=Unloaded]{background:#191f28}
    #l2-editor button[data-state=Failed]{background:#912e38}
    #l2-editor button[aria-pressed=true]{outline:2px solid #85ccf7}
    #l2-editor output{display:block;white-space:pre-line;font:12px/1.5 monospace;color:#abd9ff}
    #l2-editor h3{font-size:13px;margin:12px 0 6px}
    #l2-editor .outliner{padding:0 12px 14px;background:#20252c}
    #l2-editor .outliner [data-mode] span{float:right;color:#a4b6ce}
    #l2-editor .inspector [data-panel="bsp-edit"]{padding-top:0}
    #l2-editor [data-panel="bsp-edit"] p{margin:8px 0}
    #l2-editor [data-panel="bsp-edit"] .edit-note:empty{display:none}
    #l2-editor .outliner button:hover:not(:disabled),#l2-editor .inspector button:hover:not(:disabled){border-color:#789ccb}
    #l2-editor .outliner nav,#l2-editor .bsp-tools .buttons{display:grid;padding:0;grid-template-columns:1fr;gap:4px}
    #l2-editor .outliner button{text-align:left;border-color:transparent;background:#2b323d}
    #l2-editor .outliner button[aria-selected="true"],#l2-editor .bsp-tools button[aria-pressed="true"]{background:#254868;border-color:#558abe;outline:none}
    #l2-editor .outliner h3,#l2-editor .inspector>h3{color:#a4b6ce;font-size:11px;text-transform:uppercase;letter-spacing:1.1px}
    #l2-editor .bsp-tools,#l2-editor .world-tree{margin-top:14px;border-top:1px solid #39424e;padding:10px 0}
    #l2-editor .bsp-tools small,#l2-editor [data-panel="bsp-edit"] small{display:block;color:#aab8cc;margin:8px 0}
    #l2-editor .edit-hit{font-size:16px;font-weight:600;color:#ffbf63;margin:4px 0}
    #l2-editor .edit-detail{color:#adbed1;overflow-wrap:anywhere}
    #l2-editor .layers label{display:flex;align-items:center;gap:5px;padding:3px 0;cursor:pointer}
    #l2-editor .layers{margin:6px 0 10px}
    #l2-editor .bsp-tools details{margin:10px 0}
    #l2-editor .bsp-tools summary{cursor:pointer;color:#bcd5ea;font-weight:600;padding:6px 0}
    #l2-editor .bsp-tools [data-mode]{font-size:12px;padding:4px 6px}
    #l2-editor .bsp-tools .buttons.modes{grid-template-columns:repeat(2,minmax(0,1fr))}
    #l2-editor .bsp-tools [data-mode="triangle"]{grid-column:1/-1}
    #l2-editor .edit-material{overflow-wrap:anywhere;font-size:12px;color:#aaccef}
    #l2-editor .edit-note{color:#8ed7b5;overflow-wrap:anywhere}
    #l2-editor .edit-axes{margin-bottom:10px}
    #l2-editor .edit-axes label:nth-child(1){color:#ff8290}
    #l2-editor .edit-axes label:nth-child(2){color:#8ade8d}
    #l2-editor .edit-axes label:nth-child(3){color:#7fbcff}
    #l2-editor .metrics{display:flex;justify-content:space-between;align-items:center}
    #fps{font-size:24px;color:#a6e2bb}
    #l2-editor #frame-chart{width:100%;height:54px;min-width:0;background:#111720}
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
  mountViewport(root, header, open);
  mountBspEdit(bspPanel,bspTools,root);
  const meshSection=mountStaticMesh(meshPanel,meshTools,root);
  const tabs = [...root.querySelectorAll("[data-tab]")];
  const select = name => {
    root.dataset.section=name;
    bspTools.hidden=name!=="bsp-edit";
    meshTools.hidden=name!=="static-mesh";
    meshSection(!meshTools.hidden);
    for(const t of tabs) t.setAttribute("aria-selected", String(t.dataset.tab === name));
    for(const p of right.querySelectorAll("[data-panel]")) p.hidden = p.dataset.panel !== name;
  };
  tabs.forEach(t => t.onclick = () => select(t.dataset.tab)); select("bsp-edit");
  globalThis.l2EditorCommands = [];
  for(const b of root.querySelectorAll("[data-command]")) b.onclick = () => {
    if(globalThis.l2EditorCommands.length < 8) globalThis.l2EditorCommands.push(b.dataset.command);
    get("scene-canvas").focus();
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
  const inspect = streamingInspector(right.querySelector('[data-panel="streaming"]'));
  const samples = [];
  const sceneStatus = document.createElement("span");
  header.append(sceneStatus);
  const chart = get("frame-chart"), ctx = chart.getContext("2d");
  const drawChart = () => {
    if (!ctx || !chart.getClientRects().length) return;
    const {width:w,height:h} = chart.getBoundingClientRect();
    if (!w || !h) return;
    const dpr = window.devicePixelRatio || 1;
    const pw = Math.round(w*dpr), ph = Math.round(h*dpr);
    if(chart.width!==pw || chart.height!==ph) { chart.width=pw; chart.height=ph; }
    ctx.setTransform(pw/w,0,0,ph/h,0,0);
    ctx.clearRect(0,0,w,h);
    const max = Math.max(50,...samples);
    const plot = w-40;
    ctx.font="10px system-ui";
    for(const v of [0,16.67,33.33]) {
      const y = h-3-v*(h-6)/max;
      ctx.strokeStyle="#34404e";ctx.lineWidth=1;
      ctx.beginPath();ctx.moveTo(0,y);ctx.lineTo(plot,y);ctx.stroke();
      ctx.fillStyle="#aab8c8";ctx.fillText(v.toFixed(1),plot+4,Math.max(10,Math.min(h-2,y+3)));
    }
    ctx.strokeStyle="#79b8df";ctx.lineWidth=1.5;ctx.beginPath();
    samples.forEach((v,i)=>{const x=(119-samples.length+1+i)*plot/119,y=h-3-v*(h-6)/max;if(i===0)ctx.moveTo(x,y);else ctx.lineTo(x,y);});
    ctx.stroke();
  };
  new ResizeObserver(drawChart).observe(chart);
  window.addEventListener("l2-editor", ({detail:{channel,value}}) => {
    if(channel === "overview" || channel === "seam") {
      results[channel]={timestamp:new Date().toISOString(),browser:navigator.userAgent,report:value.split("\n")};
      try {localStorage.setItem("l2-editor-bench-v2-"+channel,JSON.stringify(results[channel]));} catch {}
      refresh(); return;
    }
    if(channel === "bsp-zones") {
      const active = value.startsWith("17_22");
      get("zone-report").textContent=value;
      get("zone-tools").hidden=!active;
      right.querySelector('[data-command="zone-toggle"]').setAttribute("aria-pressed",String(active));
      right.querySelector('[data-command="zone-portals"]').setAttribute("aria-pressed",String(value.includes("Portals only")));
      return;
    }
    if(channel === "bsp-sheets") {
      const active = value.startsWith("17_22");
      get("bsp-sheets-status").textContent=value;
      get("bsp-sheets-status").hidden=value==="Off";
      get("bsp-sheet-key").hidden=!active;
      right.querySelector('[data-command="bsp-sheets"]').setAttribute("aria-pressed",String(active));
      return;
    }
    if(!open.hidden) return;
    if(channel === "streaming") inspect(value);
    else if(channel === "bsp") right.querySelector("#bsp-preview-status").textContent=value;
    else if(channel === "bsp-canonical") get("bsp-canonical-status").textContent=value;
    else if(channel === "bsp-split") get("bsp-split-status").textContent=value;
    else if(channel === "bsp-ray") get("bsp-ray-status").textContent=value;
    else if(channel === "bsp-stream") right.querySelector("#bsp-stream-status").textContent=value;
    else if(channel === "gpu") {
      const button = root.querySelector('[data-command="gpu"]');
      button.dataset.on = value;
      button.textContent = value === "yaw" ? "GPU paused · yaw" : "GPU height (G)";
    }
    else if(channel === "blend") {
      const b = root.querySelector('[data-command="blend"]');
      b.textContent = value === "ordered" ? "Blend: Ordered" : "Blend: Normalized";
      b.dataset.on = String(value === "ordered");
    }
    else if(channel === "lod") root.querySelector('[data-command="lod"]').dataset.on=value;
    else if(channel === "status") {
      get("bench-status").textContent=value.replace(/\[[#-]+\]\s*/,"");
      get("bench-progress").value=Number(value.match(/(\d+)%/)?.[1]||0);
      const running=value.includes("BENCHMARK RUNNING");
      for(const b of root.querySelectorAll("[data-command]")) b.disabled=running ? b.dataset.command!=="cancel" : b.dataset.command==="cancel";
    } else if(channel === "report") get("bench-report").textContent=value;
    else if(channel === "metrics") {
      const [fps,ms,on,total,culling,camera,ground,...flags]=value.split("|");
      sceneStatus.textContent=fps+" FPS · "+on+"/"+total+" patches";
      get("fps").textContent=fps+" FPS";get("frame").textContent=ms+" ms";
      get("patches").textContent=on+" / "+total;get("culling").textContent=culling === "true" ? "Enter 300 m · Exit 380 m" : "All chunks requested";
      get("camera").textContent="Camera: "+camera;get("ground").textContent="Ground: "+ground;
      ["colors","yaw","holes","borders","stitch"].forEach((key,i)=>root.querySelector('[data-command="'+key+'"]').dataset.on=flags[i]);
      root.querySelector('[data-command="culling"]').dataset.on=culling;
      if(Number.isFinite(Number(ms))) samples.push(Number(ms));
      if(samples.length>120)samples.shift();
      drawChart();
    }
  });
}
