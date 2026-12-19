export const catalogUrl="/asset-compiler/catalog.json";
export const modelUrl=m=>"/asset-compiler/"+m.digest+".glb";

export async function readCatalog(){
  const res=await fetch(catalogUrl,{cache:"no-store"});
  if(!res.ok)throw Error("Каталог недоступен");
  const doc=await res.json();
  if(doc.schema!==1||!Array.isArray(doc.models)||
    doc.models.some(m=>!/^[a-f0-9]{64}$/.test(m.digest)))throw Error("Неверный каталог GLB");
  return doc.models;
}

export function mountCompiler(panel,root){
  panel.innerHTML=`
    <div class="compiler-row"><button data-edit-sources>Источники…</button><span data-current-source></span></div>
    <div class="compiler-row">
      <button data-compile="glb">Экспорт USX → GLB</button>
      <button data-compile="terrain">Собрать чанки рельефа</button>
      <strong role="status">Подключение…</strong>
    </div>
    <div class="compiler-row" data-files hidden>
      <label>Готовые модели <select aria-label="Готовые модели"></select></label>
      <a>Скачать GLB</a>
      <span></span>
    </div>
    <pre></pre>
    <small>Экспорт GLB использует Maps и StaticMeshes выбранного клиента для 17_22 и 17_23. Готовые модели хранятся в data/static-mesh. Для просмотра выберите объект в разделе Static Mesh.</small>`;
  const get=s=>panel.querySelector(s);
  const buttons=panel.querySelectorAll("[data-compile]");

  const status=get("strong");
  let token,timer,previous,digest;
  const dialog=document.createElement("dialog");
  dialog.className="editor-settings";
  dialog.setAttribute("aria-labelledby","settings-title");
  dialog.innerHTML=`
    <div class="settings-title"><h2 id="settings-title">Настройки редактора</h2>
      <button type="button" data-close aria-label="Закрыть">×</button></div>
    <h3>Источники ресурсов</h3>
    <p>Укажите папку клиента, в которой находятся Maps, Textures или StaticMeshes.</p>
    <form data-source-form>
      <input id="client-root" aria-label="Путь к клиенту" placeholder="Полный путь к папке клиента" autocomplete="off" required maxlength="4096" spellcheck="false">
      <button type="submit">Добавить и выбрать</button>
    </form>
    <p role="status" data-source-note></p>
    <div data-client-list></div>
    <small>Настройки сохраняются на этом компьютере. Удаление из списка сохраняет файлы клиента.</small>`;
  root.append(dialog);
  const form=dialog.querySelector("form"),input=form.querySelector("input");
  const note=dialog.querySelector("[data-source-note]"),listBox=dialog.querySelector("[data-client-list]");
  let saving=false,busy=false,loaded=false,activePath="";
  function controls(){
    for(const b of dialog.querySelectorAll("input,button:not([data-close])"))b.disabled=!token||busy||saving;
    buttons.forEach(b=>b.disabled=!token||busy||saving||b.dataset.compile==="glb"&&(!loaded||!activePath));
  }
  function displayPaths(paths){
    activePath=paths[0]??"";
    get("[data-current-source]").textContent=activePath||"Выберите папку клиента";
    listBox.replaceChildren();
    if(!paths.length)listBox.textContent="Источников пока нет";
    for(const [i,path] of paths.entries()){
      const row=document.createElement("div");
      const label=document.createElement("span");
      label.textContent=label.title=path;
      const choose=document.createElement(i?"button":"strong");
      choose.textContent=i?"Выбрать":"Активен";
      if(i)choose.onclick=()=>roots(path);
      const remove=document.createElement("button");
      remove.textContent="Убрать";
      remove.title="Убрать путь из настроек";
      remove.onclick=()=>roots(path,true);
      row.append(label,choose,remove);
      listBox.append(row);
    }
  }
  async function roots(value,remove=false){
    if(saving)return;
    saving=true;controls();
    note.textContent=value===undefined?"Читаю настройки…":remove?"Убираю запись…":"Проверяю папку…";
    try{
      const res=await fetch("/asset-compiler/source-root",{method:"POST",
        headers:{"Content-Type":"application/json","X-L2-Token":token},
        body:JSON.stringify({path:value,remove})});
      const data=await res.json();
      if(!res.ok)throw Error(data.error||"Источник недоступен");
      const changed=loaded&&activePath!==(data.paths[0]??"");
      displayPaths(data.paths);
      loaded=true;
      note.textContent=value===undefined?"":remove?"Путь убран из списка":"Источник выбран";
      if(value!==undefined)input.value="";
      if(changed||value!==undefined&&!remove)window.dispatchEvent(new Event("l2-source-change"));
    }catch(e){note.textContent=e.message;}
    finally{saving=false;controls();}
  }
  form.onsubmit=e=>{
    e.preventDefault();
    if(!saving&&!busy&&token)roots(input.value.trim().replace(/^"(.*)"$/,"$1").trim());
  };
  dialog.querySelector("[data-close]").onclick=()=>dialog.close();
  async function settings(){
    dialog.showModal();
    await refresh(true);
    if(!token)note.textContent=status.textContent;
    if(!input.disabled)input.focus();
  }
  root.querySelector("[data-editor-settings]").onclick=settings;
  get("[data-edit-sources]").onclick=settings;
  const select=get("[data-files] select");
  window.addEventListener("l2-glb-select",e=>{
    digest=e.detail;
    if(Array.from(select.options).some(o=>o.value===digest)){
      select.value=digest;
      select.onchange();
    }
  });
  controls();
  async function list(){
    const models=await readCatalog();
    get("[data-files]").hidden=!models.length;
    select.replaceChildren(...models.map(m=>new Option(m.path,m.digest)));
    if(!models.length)return;
    if(models.some(m=>m.digest===digest))select.value=digest;
    select.onchange=()=>{
      const m=models[select.selectedIndex];
      digest=m.digest;
      get("a").href=modelUrl(m);
      get("a").download=m.path+".glb";
      get("[data-files] span").textContent=m.vertices+" вершин · "+m.triangles+" треугольников";
    };
    select.onchange();
  }
  async function refresh(reloadPaths=false){
    clearTimeout(timer);
    try{
      const res=await fetch("/asset-compiler/status",{cache:"no-store"});
      if(!res.ok)throw Error("Для экспорта запустите L2 - Run Client в IDEA");
      const t=await res.json();
      token=t.token;
      busy=t.state==="running";
      if((reloadPaths||!loaded)&&!saving)await roots();
      status.textContent=({idle:"Готов к работе",running:"Выполняется…",done:"Готово",failed:"Ошибка сборки"})[t.state];
      get("pre").textContent=t.log;
      controls();
      if(busy)timer=setTimeout(refresh,650);
      else{
        if(t.kind==="glb"&&previous==="running")window.dispatchEvent(new Event("l2-glb-update"));
        await list();
      }
      previous=t.state;
    }catch(e){status.textContent=e.message;}
  }
  buttons.forEach(b=>b.onclick=async()=>{
    busy=true;controls();
    try{
      const headers={"X-L2-Token":token};
      if(b.dataset.compile==="glb")headers["X-L2-Source"]=encodeURIComponent(activePath);
      const res=await fetch("/asset-compiler/"+b.dataset.compile,{method:"POST",headers});
      if(res.ok)previous="running";
      if(!res.ok){
        const problem=await res.json();
        await refresh(true);
        status.textContent=problem.error||"Не удалось запустить сборку · "+res.status;
        return;
      }
      await refresh();
    }catch(e){status.textContent=e.message;busy=false;controls();}
  });
  return ()=>refresh(true);
}
