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

export function mappedSlots(model){
  const slots=new Set((model.game?.surfaces??[]).filter(s=>!s.empty).map(s=>s.slot));
  for(const slot of Object.keys(model.overrides??{}))slots.add(Number(slot));
  return slots.size;
}
export function materialSummary(model){
  const count=mappedSlots(model),bindings=Object.values(model.overrides??{});
  const auto=bindings.filter(b=>b.sourceId).length;
  const missing=model.game?.missing?.filter(i=>!model.overrides?.[i]).length;
  return ((model.game??model).billboard?"Билборд · поворот к камере · ":"")+
    (count?"Секции с текстурами · "+count:"Без материала")+
    (auto?" · Из графа · "+auto:"")+(missing?" · Не восстановлено · "+missing:"");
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

function planViewer(root){
  const dialog=document.createElement("dialog");
  dialog.className="editor-settings import-plan";
  dialog.setAttribute("aria-labelledby","plan-title");
  dialog.innerHTML=`
    <div class="settings-title"><h2 id="plan-title">План импорта</h2>
      <button data-close aria-label="Закрыть">×</button></div>
    <p data-progress role="status"></p>
    <section hidden>
      <div class="settings-title"><input type="search" placeholder="Пакет или зависимость" aria-label="Фильтр пакетов">
        <select aria-label="Статус пакета">
          <option value="all">Все пакеты</option><option value="usx">Только USX</option><option value="tested" disabled>Пробная сборка</option><option value="meshScope">USX со связями</option><option value="review">Требуют проверки</option>
          <option value="recheck">Изменения и зависимости</option><option value="large">Свыше 64 МиБ</option>
          <option value="issues">Проблемы со ссылками или чтением</option>
          <option value="unsupported">Текстуры без оценки</option>
        </select><span data-count></span></div>
      <div class="plan-list"></div>
      <div class="settings-title"><button data-compile="trial">Проверить выборку</button>
        <button data-reset-trial hidden>Сбросить выбор</button>
        <small>Отметьте до 16 USX или проверьте автоматическую выборку. Временные файлы удаляются, проект не меняется.</small></div>
    </section>`;
  root.append(dialog);
  const get=s=>dialog.querySelector(s),input=get("input"),filter=get("select"),list=get(".plan-list");
  const reasons={missing:"Нет в USX/UTX",ambiguous:"Несколько объектов",class:"Другой класс",
    "duplicate-package":"Совпадают имена пакетов","duplicate-object":"Повтор объекта",unreadable:"Ошибка чтения",
    changed:"Изменён источник",repair:"Проверить локальный файл"};
  const selected=new Set(),trial=get("[data-compile=trial]"),reset=get("[data-reset-trial]");
  let rows=null,serial=0,results=new Map();
  function selection(){
    trial.textContent=selected.size?"Проверить выбранные · "+selected.size:"Проверить выборку";
    reset.hidden=!selected.size;
    for(const box of list.querySelectorAll("input"))box.disabled=selected.size>=16&&!box.checked;
  }
  reset.onclick=()=>{selected.clear();render();};
  function render(){
    const q=input.value.toLowerCase().trim(),fragment=document.createDocumentFragment();
    let count=0;
    for(const row of rows??[]){
      const eligible=/\.usx$/i.test(row.file)&&row.mesh&&!row.error;
      const measured=results.get(row.file);
      if(filter.value==="tested"?!measured:filter.value==="usx"?!eligible:
        filter.value==="issues"?!row.issues.length:filter.value!=="all"&&!row[filter.value])continue;
      if(q&&![row.file,...row.dependencies,...row.issues.map(x=>x.path??"")].some(v=>v.toLowerCase().includes(q)))continue;
      const item=document.createElement("details"),title=document.createElement("summary");
      title.textContent=(row.review?"⚠ ":"")+row.file+" · "+row.texture+" текст. · "+row.material+" мат. · "+row.mesh+" моделей · "+(row.working/1048576).toFixed(1)+" МиБ";
      if(measured){
        title.textContent=row.file+" · "+(measured.error?"Ошибка пакета":
          "геометрия "+measured.models+"/"+measured.selected+" · материалы "+measured.ready+
          " · "+((measured.bytes?.total??0)/1048576).toFixed(1).replace(".",",")+" МиБ");
      }
      if(eligible){
        const box=document.createElement("input");
        box.type="checkbox";box.checked=selected.has(row.hash);
        box.setAttribute("aria-label","Проверить "+row.file);
        box.onclick=e=>e.stopPropagation();
        box.onchange=()=>{if(box.checked)selected.add(row.hash);else selected.delete(row.hash);selection();};
        title.prepend(box);
      }
      item.append(title);
      item.ontoggle=()=>{
        if(!item.open||item.children.length>1)return;
        const data=document.createElement("div");
        const lines=["Новые "+row.new+" · файлы проверены "+row.verified+" · только в реестре "+row.registered+" · изменены "+row.changed+" · восстановить "+row.repair,
          "Зависимости · "+(row.dependencies.join(", ")||"нет в таблице")];
        if(measured){
          if(measured.error)lines.unshift(measured.error);
          for(const err of [...(measured.errors??[]),...(measured.rejected??[])].slice(0,40))
            lines.push([err.path,err.error??err.reason].join(" · "));
          lines.push("Максимум при замерах "+(measured.peak/1048576).toFixed(1).replace(".",",")+" МиБ");
        }
        if(row.large)lines.push("Пакет свыше 64 МиБ · чтение по частям");
        if(row.qualified)lines.push("Разделены по ID · "+row.qualified);
        if(row.review&&!row.issues.length&&!row.unsupported)lines.push("Проверьте связанные пакеты");
        if(row.recheck&&!row.revisit.length)lines.push("Изменились зависимости");
        const notes=[...row.issues,...row.revisit];
        if(notes.length>100)lines.push("Первые 100 замечаний из "+notes.length+". Полный список в отчёте.");
        for(const x of notes.slice(0,100))lines.push([reasons[x.reason??x.state],x.path,x.count?"× "+x.count:null,x.expected,x.detail].filter(Boolean).join(" · "));
        for(const x of row.formats)lines.push(x.count+" × "+x.reason);
        data.textContent=lines.join("\n");item.append(data);
      };
      fragment.append(item);count++;
    }
    list.replaceChildren(fragment);selection();
    get("[data-count]").textContent=count+" из "+rows.length;
  }
  input.oninput=filter.onchange=render;
  get("[data-close]").onclick=()=>dialog.close();
  function show(){if(!dialog.open)dialog.showModal();}
  return {show,trial,ids:()=>[...selected],update(t){
    const current=++serial;
    rows=null;
    get("section").hidden=true;
    const note=get("[data-progress]"),log=t.log.trim();
    if(!["done","partial"].includes(t.state)){
      note.textContent=t.state==="failed"?log.split("\n").at(-1):log.split("\n").at(-1)||"Сверяю файлы. Библиотека не изменится.";
      return;
    }
    note.textContent=log.slice(Math.max(0,log.lastIndexOf(t.kind==="trial"?"Пробная сборка ·":"План импорта ·")));
    fetch("/asset-compiler/plan-report",{cache:"no-store"}).then(async res=>{
      if(!res.ok)throw Error();
      const report=await res.json();
      if(current!==serial)return;
      rows=report.packages;input.value="";selected.clear();
      results=new Map((report.trial?.rows??[]).map(p=>[p.file,p]));
      get("option[value=tested]").disabled=!results.size;
      filter.value=results.size?"tested":"all";render();get("section").hidden=false;
    }).catch(()=>{if(current===serial)note.textContent+="\nТаблица недоступна. Повторите расчёт.";});
  }};
}

export function mountCompiler(panel,root){
  const plan=planViewer(root);
  panel.innerHTML=`
    <div class="compiler-row"><button data-edit-sources>Источники…</button><span data-current-source></span></div>
    <div class="compiler-row">
      <button data-compile="plan" title="Проверить пакеты, связи и объём текстур без импорта">Рассчитать импорт</button>
      <button data-show-plan hidden>Открыть план</button>
      <button data-compile="glb">Экспорт USX → GLB</button>
      <button data-compile="attributes" title="Получить цвет вершин, флаги bUseBillBoard из USX и грани Cubemap">Цвет вершин, билборды и Cubemap</button>
      <button data-compile="animations" title="Восстановить цепочки AnimNext, сохранив правки">Анимации текстур</button>
      <button data-compile="textures" title="Загрузить из активного источника только текстуры текущей библиотеки без пикселей">Дозагрузить текстуры</button>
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
    <small>Экспорт GLB использует Maps, StaticMeshes, Textures и SysTextures выбранного клиента для 17_22 и 17_23. Рабочие GLB доступны в content/StaticMeshes по пакетам и группам. Сборки из assets/meshes можно восстановить без исходного клиента. Для просмотра выберите объект в разделе Static Mesh.</small>`;
  const get=s=>panel.querySelector(s);
  const buttons=[...panel.querySelectorAll("[data-compile]"),plan.trial];
  const showPlan=get("[data-show-plan]");
  showPlan.onclick=plan.show;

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
    buttons.forEach(b=>b.disabled=!token||busy||saving||["glb","surfaces","batch","animations","attributes","textures","placements","plan","trial"].includes(b.dataset.compile)&&(!loaded||!activePath)||
      ["batch","animations","attributes","textures","placements"].includes(b.dataset.compile)&&!activeRevision||b.dataset.compile==="surfaces"&&(!activeRevision||!selectedId));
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
      if(changed||value!==undefined){showPlan.hidden=true;get("pre").textContent="";}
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
    const textured=models.filter(mappedSlots).length;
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
      get("[data-files] span").textContent=m.vertices+" вершин · "+m.triangles+" треугольников"+(m.game?" · "+materialSummary(m):"");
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
      if(t.kind==="trial")status.textContent=({running:"Проверка…",done:"Проверено",partial:"Проверено с пропусками",failed:"Ошибка проверки"})[t.state];
      showPlan.hidden=!["plan","trial"].includes(t.kind);
      if(!showPlan.hidden)plan.update(t);
      const summary=t.kind==="trial"&&!busy?t.log.lastIndexOf("Пробная сборка ·"):t.kind==="plan"&&!busy?t.log.lastIndexOf("План импорта ·"):t.kind==="batch"&&!busy?t.log.search(/^Готово \d+ из /m):-1;
      get("pre").textContent=summary<0?t.log:t.log.slice(summary);
      if(["batch","animations","attributes","textures","plan","trial"].includes(t.kind)&&busy)get("pre").scrollTop=get("pre").scrollHeight;
      else if(previous==="running")get("pre").scrollTop=0;
      controls();
      if(busy)timer=setTimeout(refresh,650);
      else{
        if(["glb","rebuild","surfaces","batch","animations","attributes","textures","placements"].includes(t.kind)&&previous==="running"&&t.state!=="failed")window.dispatchEvent(new Event("l2-glb-update"));
        await list();
      }
      previous=t.state;
    }catch(e){status.textContent=e.message;}
  }
  buttons.forEach(b=>b.onclick=async()=>{
    busy=true;controls();
    try{
      const headers={"X-L2-Token":token};
      if(["glb","surfaces","batch","animations","attributes","textures","placements","plan","trial"].includes(b.dataset.compile))headers["X-L2-Source"]=encodeURIComponent(activePath);
      if(b.dataset.compile==="trial")headers["X-L2-Selection"]=plan.ids().join(",");
      if(["batch","animations","attributes","textures","placements"].includes(b.dataset.compile))headers["X-L2-Revision"]=activeRevision;
      if(b.dataset.compile==="surfaces"){
        headers["X-L2-Mesh"]=selectedId;
        headers["X-L2-Revision"]=activeRevision;
      }
      const res=await fetch("/asset-compiler/"+b.dataset.compile,{method:"POST",headers});
      if(res.ok&&b.dataset.compile==="plan")plan.show();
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
