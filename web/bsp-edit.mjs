import {compileScene,loadScene,kinds,visible,uvNeighbors} from "./bsp-scene.mjs";
import {mountGizmo} from "./bsp-gizmo.mjs";

function validTarget(target) {
  if (!Array.isArray(target)) return Number.isInteger(target) && target>=0 && target<=3;
  return target.length>0 && target.length<=4818 &&
    target.every((v,i)=>Number.isInteger(v) && v>=0 && v<4818 && (!i || target[i-1]<v));
}

// One draft per exact BCI1. Only commit the UI history after Rust accepts both meshes.
export function encodeDraft(base, draft) {
  if (!/^17_22-v1-[0-9a-f]{16}$/.test(base) || draft?.base !== base)
    throw Error("Файл от другой версии BSP");
  if (!Array.isArray(draft.moves) || draft.moves.length > 512)
    throw Error("Ожидается список до 512 правок");
  for (const row of draft.moves) {
    if (!Array.isArray(row) || row.length !== 5 ||
        !Number.isSafeInteger(row[0]) || row[0] < 0 ||
        !validTarget(row[1]) ||
        !row.slice(2).every(v => Number.isFinite(v) && Math.abs(v) <= 10000) ||
        !row.slice(2).some(v => v !== 0))
      throw Error("Проверьте треугольник и смещение до 10 000 мм");
  }
  const rows=draft.moves.map(([id,target,...delta])=>
    [id,Array.isArray(target)?"v:"+target.join(":"):target,...delta].join(","));
  const payload=[base,...rows].join(";");
  if(payload.length>2*1024*1024)throw Error("Слишком большой список правок");
  return "bsp-edit:" + payload;
}

export function mountBspEdit(panel,tools,root) {
  const labels={face:"Грань",brush:"Кисть",edge:"Ребро",vertex:"Вершина",triangle:"Треугольник"};
  const modes=["vertex","edge","face","brush","triangle"];
  tools.innerHTML=`
    <h3>Регион 17_22</h3>
    <div class="buttons">
      <button data-command="bsp-visual">Загрузить BSP</button>
      <button data-command="bsp-split">Включить правки · I</button>
    </div>
    <h3>Выделение</h3>
    <div class="buttons modes">${modes.map((key,i)=>
      '<button data-mode="'+key+'" aria-pressed="'+(key==="face")+'"><span>'+(i+1)+'</span>'+labels[key]+'</button>').join("")}</div>
    <small>ЛКМ · выбор, ПКМ · обзор<br>F · приблизить, P · луч</small>
    <details><summary>Видимость по типам</summary><div class="layers">${Object.entries(kinds).map(([k,v])=>
      '<label><input type="checkbox" checked data-kind="'+k+'">'+v+'</label>').join("")}</div></details>
    <div class="buttons">
      <button data-filter="hide">Скрыть выбранное</button>
      <button data-filter="only">Изолировать</button>
      <button data-filter="all">Показать всё</button>
    </div>
    <h3>Трансформация</h3>
    <div class="buttons">
      <button data-op="move" aria-pressed="true">Перемещение</button>
      <button data-op="rotate">Поворот</button>
      <button data-op="scale">Масштаб</button>
    </div>
    <small>Shift · точнее, Ctrl · с шагом<br>Esc · отменить</small>`;
  panel.innerHTML = `
    <p class="edit-mode"></p>
    <p class="edit-note" role="status"></p>
    <p class="edit-hit">Нет выбора</p>
    <p class="edit-detail"></p>
    <p class="edit-material"></p>
    <button data-edit="focus">К выделению · F</button>
    <fieldset disabled>
      <legend>Трансформация</legend>
      <label><select aria-label="Вид координат">
        <option value="delta">Смещение · мм</option>
        <option value="position">Положение центра · м</option>
        <option value="rotate">Поворот XYZ · градусы</option>
        <option value="scale">Масштаб · множители</option>
      </select></label>
      <div class="edit-axes">${["X","Y","Z"].map(axis =>
        '<label>'+axis+'<input type="number" step="any" min="-10000" max="10000" value="0" required></label>').join("")}</div>
      <small>Y вверх. Общие вершины двигаются и на соседних гранях.</small>
      <button data-edit="move">Применить</button>
      <div data-uv hidden>
        <h3>Текстура грани · UV</h3>
        <div class="edit-axes" style="grid-template-columns:1fr 1fr">
          ${["U","V"].map(axis=>'<label>'+axis+' · тексели<input data-uv-axis="'+axis+'" type="number" min="-16384" max="16384" step="any" required></label>').join("")}
        </div>
        <div class="buttons">
          <button data-edit="uv-apply">Сместить UV</button>
          <button data-edit="uv-reset">Исходные UV</button>
        </div>
        <label data-uv-pair>Общее ребро<select aria-label="Соседняя грань"></select></label>
        <button data-edit="uv-align">Выровнять по соседней</button>
        <small data-uv-note></small>
      </div>
      <h3>Проект</h3>
      <div class="buttons">
        <button data-edit="game">Игровой вид</button>
        <button data-edit="save">Сохранить и собрать</button>
        <button data-edit="load">Загрузить проект</button>
        <button data-edit="chunks">Открыть чанки</button>
      </div>
      <h3>История</h3>
      <div class="buttons">
        <button data-edit="undo" title="Ctrl+Z">Отменить</button>
        <button data-edit="redo" title="Ctrl+Shift+Z">Повторить</button>
        <button data-edit="reset">Сбросить всё</button>
      </div>
      <p class="edit-count"></p>
      <div class="buttons">
        <button data-edit="export">Экспорт JSON</button>
        <button data-edit="import">Импорт JSON</button>
        <button data-edit="legacy" hidden>Старый черновик</button>
      </div>
      <input type="file" hidden accept=".json,application/json">
    </fieldset>
    <small>Черновик сохраняется на диске. Ctrl+S сохраняет проект и собирает чанки.</small>`;
  const get = s => panel.querySelector(s);
  const button = name => get('[data-edit="'+name+'"]');
  const inputs = [...panel.querySelectorAll('input[type="number"]:not([data-uv-axis])')];
  const file = get('input[type="file"]');
  let base = "", moves = [], redo = [], pending = null, selected = null, running = false;
  let mesh, points, center, loading;
  let view,project,busy=false,failure="";
  let launch=new URLSearchParams(location.search).get("bsp")==="game";
  let visualReady=false,collisionReady=false;
  let preparing=true;
  queueMicrotask(()=>globalThis.l2EditorCommands.push("bsp-visual"));
  const emptyView=()=>({disabled:new Set(["portal","anti","waterAnti"]),hidden:new Set(),only:null,game:false});
  view=emptyView();
  const operation=()=>({scale:"scale",rotate:"rotate"})[get("select").value]||"move";
  const filters=[...tools.querySelectorAll("[data-kind],[data-filter]")];
  const ops=[...tools.querySelectorAll("[data-op]")];
  const note = text => get(".edit-note").textContent = text;
  let token=null, unsaved=false;
  const disk=panel.querySelector(".edit-count");
  window.addEventListener("beforeunload",e=>{
    if(unsaved){e.preventDefault();e.returnValue=true;}
  });
  async function autosave(){
    unsaved=true;
    if(!project){note("Черновик только в памяти. Экспортируйте JSON.");return;}
    const {signal}=loading;
    busy=true;
    try{
      const saved=await api("/bsp-local/draft",{method:"POST",headers:{"Content-Type":"application/json"},
        body:JSON.stringify({previous:project.version,token,draft:{base,moves}})});
      if(!signal.aborted){token=saved.token;unsaved=false;}
    }catch(e){if(!signal.aborted)note("Не сохранено · "+e.message);}
    finally{if(!signal.aborted){busy=false;refresh();}}
  }
  const absolute=()=>get("select").value==="position";
  function fields(delta=null) {
    const op=operation();
    for(const b of ops)b.setAttribute("aria-pressed",String(b.dataset.op===op));
    inputs.forEach((input,k)=>{
      if(op!=="move"){
        input.min=op==="scale"?"0.01":"-360";
        input.max=op==="scale"?"100":"360";
        input.value=String(delta?.[k]??(op==="scale"?1:0));
        return;
      }
      input.value=absolute()?String((center?.[k]??0)+(delta?.[k]??0)/1000):String(delta?.[k]??0);
      input.min=String(absolute()?(center?.[k]??0)-10:-10000);
      input.max=String(absolute()?(center?.[k]??0)+10:10000);
    });
  }
  get("select").onchange=()=>{gizmo.operation(operation());fields();};
  for(const b of ops)b.onclick=()=>{
    get("select").value=b.dataset.op==="move"?"delta":b.dataset.op;
    get("select").onchange();
  };
  const enabled=()=>base && mesh && !busy && !view.game && !pending && !running && root.dataset.section==="bsp-edit" &&
    !root.classList.contains("game");
  button("focus").onclick=()=>{
    if(!enabled() || !selected || globalThis.l2EditorCommands.length>=8)return;
    let radius=0;
    for(const id of selected.ids)
      radius=Math.max(radius,Math.hypot(...points[id].map((n,k)=>n-center[k])));
    globalThis.l2EditorCommands.push("bsp-focus:"+[...center,radius].join(","));
    root.querySelector("#scene-canvas").focus();
  };
  window.addEventListener("keydown",e=>{
    if(root.classList.contains("playing") || !enabled() || e.altKey || e.target.closest?.("input, select, textarea, [contenteditable]"))return;
    const history=(e.ctrlKey||e.metaKey) && e.code==="KeyZ";
    const digit=!e.ctrlKey && !e.metaKey && /^Digit[1-5]$/.test(e.code);
    const focus=e.code==="KeyF" && !e.ctrlKey && !e.metaKey;
    const save=(e.ctrlKey||e.metaKey)&&e.code==="KeyS";
    const op=!document.pointerLockElement&&!e.ctrlKey&&!e.metaKey&&
      ({KeyG:"move",KeyR:"rotate",KeyS:"scale"})[e.code];
    if(!history && !digit && !focus && !save && !op)return;
    e.preventDefault();
    e.stopImmediatePropagation();
    if(e.repeat)return;
    gizmo.cancel();
    if(save)button("save").click();
    else if(op)tools.querySelector('[data-op="'+op+'"]').click();
    else if(history)button(e.shiftKey?"redo":"undo").click();
    else if(focus)button("focus").click();
    else tools.querySelector('[data-mode="'+modes[Number(e.code.slice(-1))-1]+'"]').click();
  },true);
  function move(delta) {
    if(!enabled() || !selected)return;
    const row=[selected.hit,selected.ids,...delta];
    if(operation()!=="move")row.push(operation());
    submit({base,moves:[...moves,row]});
  }
  const gizmo=mountGizmo(root,{
    enabled,commit:move,preview:fields,
    pick(x,y) {
      if(globalThis.l2EditorCommands.length<8)globalThis.l2EditorCommands.push("bsp-pick:"+x+","+y);
    },
    changed(next,pivot) {
      selected=next;center=pivot;
      root.dispatchEvent(new CustomEvent("material-face",{detail:next?.face}));
      fields();refresh();
    }
  });
  for(const b of tools.querySelectorAll("[data-mode]"))b.onclick=()=>{
    for(const item of tools.querySelectorAll("[data-mode]"))item.setAttribute("aria-pressed",String(item===b));
    gizmo.mode(b.dataset.mode);
  };
  async function api(url,options={},binary=false){
    const res=await fetch(url,{...options,signal:loading.signal});
    if(!res.ok)throw Error((await res.json().catch(()=>({}))).error||"Недоступно · "+url);
    return binary?res.arrayBuffer():res.json();
  }
  let bindings={},refreshBindings=false;
  root.addEventListener("material-bindings",e=>{
    bindings=e.detail;
    if(mesh&&pending)refreshBindings=true;
    else if(mesh&&!running&&!busy)submit({base,moves},redo,view,"Материалы обновлены");
  });
  async function loadMesh() {
    loading?.abort();
    mesh=null;project=null;busy=false;failure="";view=emptyView();
    gizmo.geometry(null);
    if(!base)return;
    const {signal}=loading=new AbortController();
    try {
      const asset=name=>api("./assets/world/bsp/visual-preview/"+name,{},true);
      const [solid,sheets,catalog,saved,custom]=await Promise.all([
        asset("diagnostic-collision.bci1"),asset("surface-triangles.bscsv"),
        api("/bsp-local/catalog").catch(()=>({})),api("/bsp-project").catch(()=>null),api("/asset-compiler/materials").catch(()=>null)
      ]);
      if(!signal.aborted)bindings=custom?.targets??{};
      const data=await loadScene(solid,sheets,catalog);
      if(signal.aborted)return;
      if(data.base!==base)throw Error("Другая версия BSP");
      mesh=data;project=saved;token=saved?.recovery?.token??null;
      root.dispatchEvent(new CustomEvent("bsp-catalog",{detail:{mesh,catalog}}));
      if(launch){
        launch=false;
        if(saved){
          const buffer=await api("/bsp-local/game?version="+encodeURIComponent(saved.version??"base"),{},true);
          if(signal.aborted)return;
          submit(saved.draft,[],{...view,game:true},"Игровой BSP · 17_22",new Uint8Array(buffer));
        }else submit({base,moves:[]},[],view,"Сначала сохраните проект");
        return;
      }
      // Explicit one-way migration only. A browser copy never takes precedence.
      let legacy;
      try{legacy=JSON.parse(localStorage.getItem("l2-bsp-"+base));}catch{}
      button("legacy").hidden=!legacy?.moves?.length;
      button("legacy").onclick=()=>{
        if(confirm("Восстановить старый черновик браузера вместо текущих правок?"))submit(legacy);
      };
      const draft=saved?.recovery?.draft;
      const message=!project?"Без записи проекта · проверьте L2 - Run Client":
        draft?"Восстановлен черновик с диска":project.version?"Загружен проект":"Выберите поверхность мышью";
      if(!submit(draft||saved?.draft||{base,moves:[]},[],view,message)){
        const reason=get(".edit-note").textContent;
        submit({base,moves:[]},[],view,"Черновик не применён · "+reason);
      }
    } catch(e) {
      if(!signal.aborted){
        failure="Ошибка загрузки BSP";
        note(e.message);
        refresh();
      }
    }
  }
  function filter(next){
    submit({base,moves},redo,next,"Видимость обновлена");
  }
  for(const b of filters){
    const kind=b.dataset.kind;
    if(kind)b.onchange=()=>{
      const disabled=new Set(view.disabled);
      if(b.checked)disabled.delete(kind);else disabled.add(kind);
      filter({...view,disabled});
    };
    else b.onclick=()=>{
      if(b.dataset.filter==="all")return filter(emptyView());
      if(!selected)return;
      const ids=selected.triangles.length?selected.triangles:mesh.polygons.get(selected.face.key);
      if(b.dataset.filter==="hide")filter({...view,hidden:new Set([...view.hidden,...ids])});
      else filter({...emptyView(),only:new Set(ids)});
    };
  }
  root.addEventListener("bsp-choose",e=>{
    if(!enabled())return;
    gizmo.select(e.detail);
    if(selected)button("focus").click();
  });
  button("game").onclick=()=>filter({...view,game:!view.game});
  async function projectAction(action){
    if(!mesh||pending||running||busy)return;
    const {signal}=loading;
    busy=true;
    refresh();
    try{
      if(action==="save"){
        const draft={base,moves};
        const result=await api("/bsp-project",{method:"POST",headers:{"Content-Type":"application/json"},
          body:JSON.stringify({draft,previous:project.version,token})});
        if(signal.aborted)return;
        project={...result,draft};token=null;unsaved=false;
        note(result.manifest.game?"Игровой BSP собран · чанков "+result.manifest.chunks:"Правки сохранены · для сборки нужны зоны и материалы");
      }else if(action==="load"){
        const saved=await api("/bsp-project");
        if(signal.aborted)return;
        if(!saved.version&&!saved.recovery?.draft)throw Error("Нет сохранённого проекта");
        if(moves.length&&!confirm("Заменить черновик сохранённой версией?"))return;
        project=saved;token=saved.recovery?.token??null;
        busy=false;
        submit(saved.version?saved.draft:saved.recovery.draft,[],emptyView(),"Загружен проект");
      }else{
        const buffer=await api("/bsp-local/game?version="+encodeURIComponent(project.version??"base"),{},true);
        if(signal.aborted)return;
        busy=false;
        submit(project.draft,redo,{...view,game:true},"Игровой BSP · 17_22",new Uint8Array(buffer));
      }
    }catch(e){if(!signal.aborted)note(e.message);}
    finally {if(!signal.aborted){busy=false;refresh();}}
  }
  for(const action of ["save","load","chunks"])button(action).onclick=()=>projectAction(action);
  const uvBox=get("[data-uv]");
  const uvFields=[...uvBox.querySelectorAll("input")];
  const neighbor=get("[data-uv-pair] select");
  let offsets=new Map(),matches=[],lastFace,lastOffsets,lastBindings;
  const format=n=>Number(n.toFixed(6));
  function uvHint(){
    const match=matches[neighbor.selectedIndex];
    const current=offsets.get(selected?.face.key)??[0,0];
    const delta=match?.offset.map((v,i)=>format(v-current[i]));
    const aligned=delta?.every(v=>v===0);
    button("uv-align").disabled=!match||aligned;
    get("[data-uv-note]").textContent=!match?"Нет соседа с тем же материалом и осями UV.":
      aligned?"Рисунок совпадает по ребру.":"Поправка по ребру · U "+delta[0]+" · V "+delta[1];
  }
  neighbor.onchange=uvHint;
  function refreshUV(){
    const face=selected?.face;
    uvBox.hidden=view.game||selected?.mode!=="face"||face?.kind!=="solid"||!face.size;
    if(uvBox.hidden){lastFace=null;return;}
    if(lastFace===face&&lastOffsets===offsets&&lastBindings===bindings)return;
    const previous=lastFace===face?neighbor.value:"";
    lastFace=face;lastOffsets=offsets;lastBindings=bindings;
    const current=offsets.get(face.key)??[0,0];
    uvFields.forEach((field,i)=>field.value=String(format(current[i])));
    button("uv-reset").disabled=current.every(v=>v===0);
    matches=uvNeighbors(mesh,face,offsets,bindings);
    neighbor.replaceChildren(...matches.map(m=>new Option("Грань "+m.key,m.key)));
    if(matches.some(m=>m.key===previous))neighbor.value=previous;
    get("[data-uv-pair]").hidden=button("uv-align").hidden=!matches.length;
    uvHint();
  }
  function setUV(values){
    if(!enabled()||uvBox.hidden||!values)return;
    const key=selected.face.key,current=offsets.get(key)??[0,0];
    if(values.every((v,k)=>v===current[k]))return;
    submit({base,moves:[...moves,["uv",key,...values]]});
  }
  button("uv-apply").onclick=()=>{
    if(uvFields.every(field=>field.reportValidity()))setUV(uvFields.map(field=>field.valueAsNumber));
  };
  button("uv-align").onclick=()=>setUV(matches[neighbor.selectedIndex]?.offset);
  button("uv-reset").onclick=()=>setUV([0,0]);
  function refresh() {
    panel.dataset.active = String(Boolean(base));
    const locked=!mesh||!!pending||running||busy;
    get("fieldset").disabled = locked;
    refreshUV();
    for(const b of filters){
      if(b.dataset.kind)b.checked=!view.disabled.has(b.dataset.kind);
      b.disabled=locked||view.game||(!selected&&["only","hide"].includes(b.dataset.filter));
    }
    for(const b of ops)b.disabled=locked||view.game;
    button("game").textContent=view.game?"Вернуться в редактор":"Игровой вид";
    button("save").disabled=button("load").disabled=!project||view.game;
    button("chunks").disabled=!project||JSON.stringify(project.draft.moves)!==JSON.stringify(moves);
    button("chunks").title=button("chunks").disabled?"Сначала сохраните текущие изменения":"Открыть сохранённый регион на весь экран";
    get(".edit-material").textContent=selected?[
      kinds[selected.face.kind],selected.face.name||"Материал без привязки",
      selected.face.material==null?"":"№ "+selected.face.material,
      selected.face.flags==null?"":"Флаги 0x"+(selected.face.flags>>>0).toString(16).padStart(8,"0"),
      selected.face.size?(selected.face.program?.kind==="wavePreview"?"Анимация воды без отражения · ":
        selected.face.program?.kind==="staticPanPreview"?"Облака без движения · ":"Текстура ")+selected.face.size.join("×"):"Предпросмотр цветом"
    ].filter(Boolean).join(" · "):"";
    tools.querySelector('[data-command="bsp-split"]').textContent=base?"Выключить правки · I":"Включить правки · I";
    get(".edit-mode").textContent = base ? (mesh?(view.game?"Игровой вид · 17_22":"BSP · 17_22"):failure||"Загрузка привязок…") :
      preparing?"Загрузка BSP…":"BSP отключён · проверьте диагностику";
    get(".edit-hit").textContent = selected ? labels[selected.mode]+" · "+
      ({face:selected.face.key,brush:selected.face.brush,vertex:selected.ids[0],edge:selected.ids.join(" — "),triangle:selected.hit})[selected.mode] : "Нет выбора";
    get(".edit-detail").textContent = selected ?
      "Вершин "+selected.ids.length+(selected.triangles.length?" · Треугольников "+selected.triangles.length:"") :
      view.game?"Служебные поверхности скрыты. Для правок вернитесь в редактор.":mesh?"Щёлкните по поверхности в сцене.":"";
    button("move").disabled = !selected;
    button("focus").disabled = !selected || locked;
    for(const field of [...inputs,get("select")])field.disabled=!selected;
    button("import").disabled=view.game;
    button("undo").disabled = button("reset").disabled = view.game||!moves.length;
    button("redo").disabled = view.game||!redo.length;
    disk.textContent = "Правок " + moves.length + " из 512" + (unsaved?" · не сохранено":token?" · черновик на диске":"");
    panel.dataset.ready=String(!!mesh&&!pending&&!busy);
    panel.dataset.dirty=String(unsaved);
    panel.dataset.preview=String(view.game);
    root.dispatchEvent(new Event("bsp-state"));
  }
  function submit(draft,future=[],next=view,message="",packet=null) {
    if (pending || !mesh || !base || running || busy) return false;
    try {
      if (globalThis.l2EditorCommands.length >= 8) throw Error("Очередь занята, повторите");
      const scene=packet?{points:mesh.points,shown:project.manifest?.shown??mesh.faces.filter((face,id)=>visible(face,id,next)).length}:compileScene(mesh,draft,{...next,bindings});
      pending = {offsets:scene.offsets??offsets,moves:draft.moves,redo:future,points:scene.points,view:next,message,shown:scene.shown,packet:!!packet};
      globalThis.l2BspPacket=packet||scene.bytes;
      globalThis.l2EditorCommands.push("bsp-edit:scene");
      note("Проверяем сетку и коллизии…");
      refresh();
      return true;
    } catch (e) { note(e.message);refresh();return false; }
  }
  button("move").onclick = () => {
    if (!selected || !inputs.every(i => i.reportValidity())) return;
    move(inputs.map((input,k)=>absolute()?(input.valueAsNumber-center[k])*1000:input.valueAsNumber));
  };
  button("undo").onclick = () => submit({base,moves:moves.slice(0,-1)}, [...redo,moves.at(-1)]);
  button("redo").onclick = () => submit({base,moves:[...moves,redo.at(-1)]}, redo.slice(0,-1));
  button("reset").onclick = () => {
    if (confirm("Сбросить все локальные правки этой сетки?")) submit({base,moves:[]},moves.slice().reverse());
  };
  button("export").onclick = () => {
    const a = document.createElement("a");
    a.href = URL.createObjectURL(new Blob([JSON.stringify({base,moves})],{type:"application/json"}));
    a.download = base+".json";
    a.click();
    setTimeout(() => URL.revokeObjectURL(a.href),1000);
  };
  button("import").onclick = () => file.click();
  file.onchange = async () => {
    const f = file.files[0];
    file.value = "";
    if (!f) return;
    try {
      if (f.size > 3*1024*1024) throw Error("Файл больше 3 МБ");
      const draft = JSON.parse(await f.text());
      compileScene(mesh,draft);
      if (!moves.length || confirm("Заменить текущие правки данными из файла?")) submit(draft);
    } catch (e) { note(e.message); }
  };
  window.addEventListener("l2-editor", ({detail:{channel,value}}) => {
    if (channel === "bsp-edit-base") {
      base = value;
      pending = null;
      moves = []; redo = [];
      note("");
      loadMesh();
    } else if(channel==="bsp-view") {
      gizmo.view(JSON.parse(value));
      return;
    } else if (channel === "bsp" || channel === "bsp-canonical" || channel === "bsp-split") {
      if(preparing){
        if(channel==="bsp")visualReady=value.startsWith("VISUAL ONLY");
        if(channel==="bsp-canonical")collisionReady=value.startsWith("Diagnostic f64");
        if(visualReady&&collisionReady){
          preparing=false;
          globalThis.l2EditorCommands.push("bsp-split");
          visualReady=collisionReady=false;
        }
      }
      if(channel==="bsp")tools.querySelector('[data-command="bsp-visual"]').textContent=
        value.startsWith("VISUAL ONLY")?"Выгрузить BSP":"Загрузить BSP";
      if (!base && value !== "Off") {
        if(/error/i.test(value)){
          preparing=false;refresh();note("Проверьте файлы BSP в content/Maps/17_22/BSP/base");
        }else if(preparing)note("Подготовка поверхностей и коллизий…");
        else note(value);
      }
      return;
    } else if (channel === "bsp-selection") {
      if(!view.game&&!pending)gizmo.select(value === "" ? null : Number(value));
    } else if (channel === "bsp-edit-result" && pending) {
      if (value === "ok") {
        ({moves,redo,points,view,offsets}=pending);
        if(view.game||selected&&!visible(selected.face,selected.hit,view))gizmo.select(null);
        gizmo.geometry(mesh,points);
        if(pending.packet&&!root.classList.contains("game"))root.querySelector("#editor-hide").click();
        note((pending.message||"Применено")+" · видно "+pending.shown);
        if(!pending.message||pending.message==="Загружен проект"){
          autosave();
        }
      } else {
        const message={
          "Collapsed or flipped triangle":"сдвиг вырождает или переворачивает соседнюю грань. Уменьшите расстояние.",
          "BSP split position loses triangle orientation":"теряется точность отображения. Уменьшите расстояние."
        };
        note("Правка отклонена · "+(message[value]||value));
      }
      pending = null;
      if(refreshBindings){refreshBindings=false;submit({base,moves},redo,view,"Материалы обновлены");}
    } else if (channel === "status") {
      const next=value.includes("BENCHMARK RUNNING");
      if(next===running)return;
      running=next;
    } else return;
    refresh();
  });
  refresh();
}
