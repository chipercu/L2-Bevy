import {editorMesh,replay} from "./bsp-selection.mjs";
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
      <button data-command="bsp-visual">Загрузить BSP · F2</button>
      <button data-command="bsp-split">Включить правки · I</button>
    </div>
    <h3>Выделение</h3>
    <div class="buttons">${modes.map((key,i)=>
      '<button data-mode="'+key+'" aria-pressed="'+(key==="face")+'"><span>'+(i+1)+'</span>'+labels[key]+'</button>').join("")}</div>
    <small>ЛКМ · выбрать в сцене<br>ПКМ · поворот камеры<br>P · луч из центра</small>
    <h3>Перемещение</h3>
    <small>Тяните стрелку X, Y или Z.<br>Shift · точная правка<br>Ctrl · шаг 10 мм<br>Esc · отменить перенос</small>`;
  panel.innerHTML = `
    <p class="edit-mode"></p>
    <p class="edit-hit">Нет выбора</p>
    <p class="edit-detail"></p>
    <button data-edit="focus">К выделению · F</button>
    <fieldset disabled>
      <legend>Трансформация</legend>
      <label><select aria-label="Вид координат">
        <option value="delta">Смещение · мм</option>
        <option value="position">Положение центра · м</option>
      </select></label>
      <div class="edit-axes">${["X","Y","Z"].map(axis =>
        '<label>'+axis+'<input type="number" step="any" min="-10000" max="10000" value="0" required></label>').join("")}</div>
      <small>Y вверх. Общие вершины двигаются и на соседних гранях.</small>
      <button data-edit="move">Применить</button>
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
      </div>
      <input type="file" hidden accept=".json,application/json">
    </fieldset>
    <p class="edit-note" role="status"></p>
    <small>Локальная копия. I переключает исходную сетку и правки. После изменения заново включите K и U.</small>`;
  const get = s => panel.querySelector(s);
  const button = name => get('[data-edit="'+name+'"]');
  const inputs = [...panel.querySelectorAll('input[type="number"]')];
  const file = get('input[type="file"]');
  let base = "", moves = [], redo = [], pending = null, selected = null, running = false;
  let mesh, points, center, loading, lastHit=null;
  const note = text => get(".edit-note").textContent = text;
  const storage = () => "l2-bsp-" + base;
  const absolute=()=>get("select").value==="position";
  function fields(delta=null) {
    inputs.forEach((input,k)=>{
      input.value=absolute()?String((center?.[k]??0)+(delta?.[k]??0)/1000):String(delta?.[k]??0);
      input.min=String(absolute()?(center?.[k]??0)-10:-10000);
      input.max=String(absolute()?(center?.[k]??0)+10:10000);
    });
  }
  get("select").onchange=()=>fields();
  const enabled=()=>base && mesh && !pending && !running && root.dataset.section==="bsp-edit" &&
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
    if(!enabled() || e.altKey || e.target.closest?.("input, select, textarea, [contenteditable]"))return;
    const history=(e.ctrlKey||e.metaKey) && e.code==="KeyZ";
    const digit=!e.ctrlKey && !e.metaKey && /^Digit[1-5]$/.test(e.code);
    const focus=e.code==="KeyF" && !e.ctrlKey && !e.metaKey;
    if(!history && !digit && !focus)return;
    e.preventDefault();
    e.stopImmediatePropagation();
    if(e.repeat)return;
    gizmo.cancel();
    if(history)button(e.shiftKey?"redo":"undo").click();
    else if(focus)button("focus").click();
    else tools.querySelector('[data-mode="'+modes[Number(e.code.slice(-1))-1]+'"]').click();
  },true);
  function move(delta) {
    if(!enabled() || !selected)return;
    submit({base,moves:[...moves,[selected.hit,selected.ids,...delta]]});
  }
  const gizmo=mountGizmo(root,{
    enabled,commit:move,preview:fields,
    pick(x,y) {
      if(globalThis.l2EditorCommands.length<8)globalThis.l2EditorCommands.push("bsp-pick:"+x+","+y);
    },
    changed(next,pivot) {
      selected=next;center=pivot;
      fields();refresh();
    }
  });
  for(const b of tools.querySelectorAll("[data-mode]"))b.onclick=()=>{
    for(const item of tools.querySelectorAll("[data-mode]"))item.setAttribute("aria-pressed",String(item===b));
    gizmo.mode(b.dataset.mode);
  };
  async function loadMesh() {
    loading?.abort();
    mesh=null;lastHit=null;
    gizmo.geometry(null);
    if(!base)return;
    const {signal}=loading=new AbortController();
    try {
      const response=await fetch("./assets/world/bsp/visual-preview/diagnostic-collision.bci1",{signal});
      if(!response.ok)throw Error("Ошибка загрузки BSP "+response.status);
      const data=await editorMesh(await response.arrayBuffer(),base);
      if(signal.aborted)return;
      mesh=data;
      points=replay(mesh,moves);
      gizmo.geometry(mesh,points);
      gizmo.select(lastHit);
    } catch(e) {if(!signal.aborted)note(e.message);}
  }
  function refresh() {
    panel.dataset.active = String(Boolean(base));
    get("fieldset").disabled = !base || !!pending || running;
    tools.querySelector('[data-command="bsp-split"]').textContent=base?"Выключить правки · I":"Включить правки · I";
    get(".edit-mode").textContent = base ? (mesh?"BSP · 17_22":"Загрузка привязок…") :
      "Загрузите BSP слева, затем включите правки.";
    get(".edit-hit").textContent = selected ? labels[selected.mode]+" · "+
      ({face:selected.face.key,brush:selected.face.brush,vertex:selected.ids[0],edge:selected.ids.join(" — "),triangle:selected.hit})[selected.mode] : "Нет выбора";
    get(".edit-detail").textContent = selected ?
      "Вершин "+selected.ids.length+(selected.triangles.length?" · Треугольников "+selected.triangles.length:"") :
      base?"Щёлкните по поверхности в сцене.":"";
    button("move").disabled = !selected;
    button("focus").disabled = !selected || !!pending || running;
    for(const field of [...inputs,get("select")])field.disabled=!selected;
    button("undo").disabled = button("reset").disabled = !moves.length;
    button("redo").disabled = !redo.length;
    get(".edit-count").textContent = "Правок " + moves.length + " из 512";
  }
  function submit(draft, future = []) {
    if (pending || !base || running) return;
    try {
      const command = encodeDraft(base,draft);
      if (globalThis.l2EditorCommands.length >= 8) throw Error("Очередь занята, повторите");
      pending = {moves:draft.moves, redo:future};
      globalThis.l2EditorCommands.push(command);
      note("Проверяем сетку и коллизии…");
      refresh();
    } catch (e) { note(e.message); }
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
      encodeDraft(base,draft);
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
      if (base) {
        try {
          const saved = localStorage.getItem(storage());
          if (saved) submit(JSON.parse(saved));
        } catch { note("Не удалось прочитать локальные правки"); }
      }
    } else if(channel==="bsp-view") {
      gizmo.view(JSON.parse(value));
      return;
    } else if (channel === "bsp" || channel === "bsp-canonical" || channel === "bsp-split") {
      if(channel==="bsp")tools.querySelector('[data-command="bsp-visual"]').textContent=
        value.startsWith("VISUAL ONLY")?"Выгрузить BSP · F2":"Загрузить BSP · F2";
      if (!base && value !== "Off") note(value);
      return;
    } else if (channel === "bsp-selection") {
      lastHit = value === "" ? null : Number(value);
      gizmo.select(lastHit);
    } else if (channel === "bsp-edit-result" && pending) {
      if (value === "ok") {
        ({moves,redo} = pending);
        if(mesh) {
          points=replay(mesh,moves);
          gizmo.geometry(mesh,points);
        }
        try {
          if (moves.length) localStorage.setItem(storage(),JSON.stringify({base,moves}));
          else localStorage.removeItem(storage());
          note("Применено и сохранено в браузере");
        } catch { note("Применено только в памяти. Экспортируйте JSON до выхода из режима."); }
      } else {
        const message={
          "Collapsed or flipped triangle":"сдвиг вырождает или переворачивает соседнюю грань. Уменьшите расстояние.",
          "BSP split position loses triangle orientation":"теряется точность отображения. Уменьшите расстояние."
        };
        note("Правка отклонена · "+(message[value]||value));
      }
      pending = null;
    } else if (channel === "status") {
      const next=value.includes("BENCHMARK RUNNING");
      if(next===running)return;
      running=next;
    } else return;
    refresh();
  });
  refresh();
}
