export const catalogUrl="/asset-compiler/catalog.json";
export const modelUrl=m=>"/asset-compiler/"+m.digest+".glb";

export async function catalogSnapshot(revision){
  const res=await fetch(revision?catalogUrl+"?revision="+encodeURIComponent(revision):catalogUrl,{cache:"no-store"});
  if(!res.ok)throw Error("Каталог недоступен. Проверьте реестр или пересоберите модели.");
  const doc=await res.json();
  if(doc.schema!==1||!Array.isArray(doc.models)||
    doc.models.some(m=>!/^[a-f0-9]{64}$/.test(m.digest)||(m.game&&!/^[a-f0-9]{64}$/.test(m.game.digest))))throw Error("Неверный каталог GLB");
  return doc;
}

export async function readCatalog(){return (await catalogSnapshot()).models;}

function mountDependencies(root){
  const popup=document.createElement("dialog");
  popup.className="editor-settings package-viewer dependency-viewer";
  popup.setAttribute("aria-labelledby","dependency-title");
  popup.innerHTML='<div class="settings-title"><button data-back>← Назад</button><h2 id="dependency-title"></h2>'+
    '<button data-close aria-label="Закрыть">×</button></div><small></small><div data-links></div>';
  root.append(popup);
  const get=s=>popup.querySelector(s);
  get("[data-close]").onclick=()=>popup.close();
  const statuses={"null":"Не назначено",absent:"Свойство отсутствует","missing-package":"Нет пакета",
    "missing-object":"Нет объекта","ambiguous-object":"Несколько объектов","class-mismatch":"Класс не совпадает"};
  return (byId,start)=>{
    const history=[];
    function draw(id){
      const a=byId.get(id);
      get("h2").textContent=a.path;
      get("small").textContent=a.classPath+" · ID "+a.id+" · "+a.file+" · № "+a.ref;
      get("[data-back]").hidden=!history.length;
      const body=get("[data-links]");
      body.replaceChildren();
      function heading(text){
        const h=document.createElement("h3");
        h.textContent=text;
        body.append(h);
      }
      function row(label,target,fallback){
        const line=document.createElement("div");
        line.className="material-field";
        const port=document.createElement("strong");
        port.textContent=label;
        const el=document.createElement(target?"button":"span");
        if(target){
          el.dataset.assetId=target.id;
          el.textContent=target.path;
          el.title=target.classPath+" · "+target.id;
          el.onclick=()=>{history.push(id);draw(target.id);};
        }else el.textContent=fallback;
        line.append(port,el);
        body.append(line);
      }
      if(a.ir){
        heading("Параметры · "+a.ir.op+" · узлов "+a.ir.order.length);
        for(const p of a.ir.tags)row(p.name,null,p.symbol??(p.value===null?p.kind:String(p.value)));
      }
      if(a.kind==="unsupported")heading("Связи этого класса пока не читаются");
      else if(a.links.length){
        heading((a.kind==="mesh"?"Слоты":"Входы")+" · "+a.links.length+"   /   Уникальных ресурсов · "+a.dependencies.length);
        for(const l of a.links){
          const label=l.slot===undefined?l.property:"Слот "+l.slot;
          row(label,byId.get(l.targetId),[statuses[l.status]??l.status,l.path].filter(Boolean).join(" · "));
        }
      }else heading("Нет записанных входов");
      const users=[...byId.values()].filter(r=>r.dependencies.includes(id));
      if(users.length){
        heading("Где используется · "+users.length);
        for(const r of users)row(r.kind==="mesh"?"Модель":"Материал",r);
      }
      popup.scrollTop=0;
    }
    get("[data-back]").onclick=()=>{if(history.length)draw(history.pop());};
    draw(start);
    popup.showModal();
  };
}

export function mountCompiler(panel,root){
  panel.innerHTML=`
    <div class="compiler-row"><button data-edit-sources>Источники…</button><span data-current-source></span></div>
    <div class="compiler-row">
      <button data-compile="glb">Экспорт USX → GLB</button>
      <button data-compile="batch" title="Обработать непустые секции текущего каталога. Готовые материалы будут сохранены.">Материалы всех моделей</button>
      <button data-compile="placements" title="Сверить активные карты, геометрию и чанки. Сохранить локальный отчёт.">Проверить размещения</button>
      <button data-compile="rebuild" title="Собрать текущую версию из локальных GLB без исходного клиента">Пересобрать модели</button>
      <button data-compile="terrain">Собрать чанки рельефа</button>
      <strong role="status">Подключение…</strong>
    </div>
    <div class="compiler-row" data-files hidden>
      <label>Готовые модели <select aria-label="Готовые модели"></select></label>
      <label data-history hidden>Версия <select aria-label="Версия библиотеки"></select></label>
      <button data-compile="surfaces" title="Импорт текстур и материала выбранной модели из активного источника">Материалы выбранной модели</button>
      <button data-dependencies>Связи</button>
      <a>Скачать GLB</a>
      <span></span>
    </div>
    <small data-graph-note></small>
    <pre></pre>
    <small>Экспорт GLB использует Maps, StaticMeshes, Textures и SysTextures выбранного клиента для 17_22 и 17_23. Рабочие GLB хранятся в content/meshes. Сборки из assets/meshes можно восстановить без исходного клиента. Для просмотра выберите объект в разделе Static Mesh.</small>`;
  const get=s=>panel.querySelector(s);
  const buttons=panel.querySelectorAll("[data-compile]");

  const status=get("strong");
  let token,timer,previous,digest,selectedId,activeRevision;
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
    buttons.forEach(b=>b.disabled=!token||busy||saving||["glb","surfaces","batch","placements"].includes(b.dataset.compile)&&(!loaded||!activePath)||
      ["batch","placements"].includes(b.dataset.compile)&&!activeRevision||b.dataset.compile==="surfaces"&&(!activeRevision||!selectedId));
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
  const inspect=mountDependencies(root);
  const select=get("[data-files] select");
  window.addEventListener("l2-glb-select",e=>{
    digest=e.detail;
    if(Array.from(select.options).some(o=>o.value===digest)){
      select.value=digest;
      select.onchange();
    }
  });
  controls();
  const versions=get("[data-history] select");
  let request=0;
  versions.onchange=()=>{
    activeRevision=null;
    controls();
    list(versions.value).catch(e=>status.textContent=e.message);
  };
  async function list(revision){
    const serial=++request;
    const doc=await catalogSnapshot(revision);
    if(serial!==request)return;
    const {models,registry,errors=[]}=doc;
    const textured=models.filter(m=>m.game?.surfaces).length;
    activeRevision=doc.revision===doc.current&&models.length?doc.revision:null;
    get("[data-history]").hidden=!doc.versions?.length;
    versions.replaceChildren(...(doc.versions??[]).map(id=>new Option(
      (id===doc.current?"Текущая · ":"")+id.slice(0,10),id,false,id===doc.revision)));
    versions.title=doc.revision??"";
    const assets=new Map((registry?.schema===1?registry.assets:[]).map(a=>[a.id,a]));
    get("[data-graph-note]").textContent=!models.length?"":!assets.size?"Для просмотра связей повторите экспорт GLB":
      "Моделей · "+models.length+"   /   С текстурами · "+textured+"   /   Ресурсов · "+assets.size+"   /   Проблем со связями · "+registry.issues+
      (errors.length?"   /   Без геометрии GLB · "+errors.length:"")+
      (doc.current===doc.revision&&doc.current&&!models[0]?.game?"   /   Для восстановления сборки нажмите «Пересобрать модели».":"")+
      (doc.current!==doc.revision?"   /   Архивная версия для просмотра. Сцена использует текущую.":"");
    get("[data-files]").hidden=!models.length;
    select.replaceChildren(...models.map(m=>new Option(m.path,m.digest)));
    if(!models.length)return;
    const match=models.find(m=>m.assetId&&m.assetId===selectedId)??models.find(m=>m.digest===digest);
    if(match)select.value=match.digest;
    select.onchange=()=>{
      const m=models[select.selectedIndex];
      digest=m.digest;
      selectedId=m.assetId;
      controls();
      const links=get("[data-dependencies]");
      links.disabled=!assets.has(m.assetId);
      links.onclick=()=>inspect(assets,m.assetId);
      get("a").href=modelUrl(m);
      get("a").download=m.path+".glb";
      get("[data-files] span").textContent=m.vertices+" вершин · "+m.triangles+" треугольников"+(m.game?.surfaces?" · Секции с текстурами · "+m.game.surfaces.length:"");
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
      status.textContent=({idle:"Готов к работе",running:"Выполняется…",done:"Готово",partial:"Каталог обновлён частично",failed:"Ошибка сборки"})[t.state];
      if(t.kind==="batch"&&t.state==="partial")status.textContent="Готово с пропусками";
      const summary=t.kind==="batch"&&!busy?t.log.search(/^Готово \d+ из /m):-1;
      get("pre").textContent=summary<0?t.log:t.log.slice(summary);
      if(t.kind==="batch"&&busy)get("pre").scrollTop=get("pre").scrollHeight;
      else if(previous==="running")get("pre").scrollTop=0;
      controls();
      if(busy)timer=setTimeout(refresh,650);
      else{
        if(["glb","rebuild","surfaces","batch","placements"].includes(t.kind)&&previous==="running"&&t.state!=="failed")window.dispatchEvent(new Event("l2-glb-update"));
        await list();
      }
      previous=t.state;
    }catch(e){status.textContent=e.message;}
  }
  buttons.forEach(b=>b.onclick=async()=>{
    busy=true;controls();
    try{
      const headers={"X-L2-Token":token};
      if(["glb","surfaces","batch","placements"].includes(b.dataset.compile))headers["X-L2-Source"]=encodeURIComponent(activePath);
      if(["batch","placements"].includes(b.dataset.compile))headers["X-L2-Revision"]=activeRevision;
      if(b.dataset.compile==="surfaces"){
        headers["X-L2-Mesh"]=selectedId;
        headers["X-L2-Revision"]=activeRevision;
      }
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
