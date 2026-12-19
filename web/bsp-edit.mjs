// One draft per exact BCI1. Only commit the UI history after Rust accepts both meshes.
export function encodeDraft(base, draft) {
  if (!/^17_22-v1-[0-9a-f]{16}$/.test(base) || draft?.base !== base)
    throw Error("Файл от другой версии BSP");
  if (!Array.isArray(draft.moves) || draft.moves.length > 512)
    throw Error("Ожидается список до 512 правок");
  for (const row of draft.moves) {
    if (!Array.isArray(row) || row.length !== 5 ||
        !Number.isSafeInteger(row[0]) || row[0] < 0 ||
        !Number.isInteger(row[1]) || row[1] < 0 || row[1] > 3 ||
        !row.slice(2).every(v => Number.isFinite(v) && Math.abs(v) <= 10000) ||
        !row.slice(2).some(v => v !== 0))
      throw Error("Проверьте треугольник и смещение до 10 000 мм");
  }
  return "bsp-edit:" + [base, ...draft.moves.map(row => row.join(","))].join(";");
}

export function mountBspEdit(panel) {
  panel.innerHTML = `
    <h3>Правка BSP · 17_22</h3>
    <div class="buttons">
      <button data-command="bsp-visual">1 · Загрузить F2</button>
      <button data-command="bsp-split">2 · Правки I</button>
    </div>
    <p class="edit-mode">Загрузите BSP, затем включите правки.</p>
    <fieldset disabled>
      <legend>Выбор в центре кадра</legend>
      <button data-command="bsp-ray">Выбрать треугольник · P</button>
      <p class="edit-hit">Нет выбора</p>
      <label>Сдвинуть
        <select>
          <option value="3">Три вершины</option>
          <option value="0">A · красная</option>
          <option value="1">B · зелёная</option>
          <option value="2">C · синяя</option>
        </select>
      </label>
      <p>Смещение, мм · Y вверх</p>
      <div class="edit-axes">${["X","Y","Z"].map(axis =>
        '<label>'+axis+'<input type="number" step="any" min="-10000" max="10000" value="0" required></label>').join("")}</div>
      <p><small>Общие вершины сдвинутся и у соседних треугольников. После правки повторно включите K и U.</small></p>
      <div class="buttons">
        <button data-edit="move">Применить</button>
        <button data-edit="undo">Отменить</button>
        <button data-edit="redo">Повторить</button>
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
    <small>Локальная копия. Кнопка I переключает оригинал и правки. Внешние файлы и Model400 не меняются.</small>`;
  const get = s => panel.querySelector(s);
  const button = name => get('[data-edit="'+name+'"]');
  const inputs = [...panel.querySelectorAll('input[type="number"]')];
  const file = get('input[type="file"]');
  let base = "", moves = [], redo = [], pending = null, hit = null, running = false;
  const note = text => get(".edit-note").textContent = text;
  const storage = () => "l2-bsp-" + base;
  function refresh() {
    panel.dataset.active = String(Boolean(base));
    get("fieldset").disabled = !base || !!pending || running;
    get(".edit-mode").textContent = base ? "Правки включены · сетка " + base.slice(-8) :
      "Загрузите BSP, затем включите правки.";
    get(".edit-hit").textContent = hit === null ? "Нет выбора" : "Треугольник № " + hit;
    button("move").disabled = hit === null;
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
    if (hit === null || !inputs.every(i => i.reportValidity())) return;
    const row = [hit,Number(get("select").value),...inputs.map(i => i.valueAsNumber)];
    submit({base,moves:[...moves,row]});
  };
  button("undo").onclick = () => submit({base,moves:moves.slice(0,-1)}, [...redo,moves.at(-1)]);
  button("redo").onclick = () => submit({base,moves:[...moves,redo.at(-1)]}, redo.slice(0,-1));
  button("reset").onclick = () => {
    if (confirm("Сбросить все локальные правки этой сетки?")) submit({base,moves:[]},moves.slice().reverse());
  };
  button("export").onclick = () => {
    const a = document.createElement("a");
    a.href = URL.createObjectURL(new Blob([JSON.stringify({base,moves},null,2)],{type:"application/json"}));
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
      if (f.size > 131072) throw Error("Файл больше 128 КБ");
      const draft = JSON.parse(await f.text());
      encodeDraft(base,draft);
      if (!moves.length || confirm("Заменить текущие правки данными из файла?")) submit(draft);
    } catch (e) { note(e.message); }
  };
  window.addEventListener("l2-editor", ({detail:{channel,value}}) => {
    if (channel === "bsp-edit-base") {
      base = value;
      hit = pending = null;
      moves = []; redo = [];
      note("");
      if (base) {
        try {
          const saved = localStorage.getItem(storage());
          if (saved) submit(JSON.parse(saved));
        } catch { note("Не удалось прочитать локальные правки"); }
      }
    } else if (channel === "bsp" || channel === "bsp-canonical" || channel === "bsp-split") {
      if (!base && value !== "Off") note(value);
      return;
    } else if (channel === "bsp-selection") {
      hit = value === "" ? null : Number(value);
    } else if (channel === "bsp-edit-result" && pending) {
      if (value === "ok") {
        ({moves,redo} = pending);
        try {
          if (moves.length) localStorage.setItem(storage(),JSON.stringify({base,moves}));
          else localStorage.removeItem(storage());
          note("Применено и сохранено в браузере");
        } catch { note("Применено только в памяти. Экспортируйте JSON до выхода из режима."); }
      } else note("Правка отклонена · "+value);
      pending = null;
    } else if (channel === "status") {
      running = value.includes("BENCHMARK RUNNING");
    } else return;
    refresh();
  });
  refresh();
}
