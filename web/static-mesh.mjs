import {projection} from "./bsp-selection.mjs";
import {mountWorld} from "./static-world.mjs";
import {mountPreview} from "./static-glb.mjs";

import {mountMeshGizmo,rowId} from "./mesh-gizmo.mjs";

const colors=["#ffb35d","#5ce0cb"];
const labels={
  external:"Найдена в USX",local:"Внутри карты","missing-package":"Нет пакета",
  "missing-object":"Нет объекта","ambiguous-package":"Несколько пакетов",
  "ambiguous-object":"Несколько объектов","class-mismatch":"Другой класс",
  absent:"Свойство отсутствует",null:"Нулевая ссылка",invalid:"Неверная ссылка",
  "outside-level":"Вне уровня","invalid-actor":"Ошибка чтения"
};

export function rowsFor(region){
  const models=new Map(region.models.map(m=>[m.ref,m]));
  return region.actors.map(actor=>{
    const mesh=models.get(actor.meshRef);
    const path=mesh?.path??"";
    const pkg=path.split(".")[0];
    const found=["external","local"].includes(actor.status);
    return {instanceId:region.map?.file?rowId(region.map.file.slice(0,5),actor.ref):null,actor,mesh,path,pkg,found,search:[actor.name,actor.ref,path].join(" ").toLowerCase()};
  });
}
export function pickMarker(markers,x,y){
  let best=null,distance=81;
  for(const m of markers){
    const d=(m.x-x)**2+(m.y-y)**2;
    if(d<distance||(best&&d===distance&&m.depth<best.depth)){
      best=m;distance=d;
    }
  }
  return best?.row??null;
}

export function mountStaticMesh(panel,tools,root){
  tools.innerHTML=`
    <h3>Размещения</h3>
    <label>Карта<select data-region disabled></select></label>
    <label>Наличие модели<select data-status>
      <option value="all">Все объекты</option><option value="found">Модель найдена</option>
      <option value="missing">Нет привязки</option></select></label>
    <label>Пакет<select data-package></select></label>
    <label>Поиск<input type="search" placeholder="Модель или №" maxlength="120"></label>
    <p style="color:${colors[1]}">● Модель найдена</p>
    <p style="color:${colors[0]}">● Нет привязки</p>
    <small>ЛКМ · выбрать поверхность<br>Двойной щелчок · приблизить</small>
    <small>Выберите модель на карте или включите метки для выбора по точке. Метки видны сквозь рельеф.</small>
    <button data-clear>Сбросить фильтры</button>`;
  panel.innerHTML=`
    <h3>Static Mesh</h3>
    <label><input type="checkbox" data-mesh-world checked> Модели на карте</label>
    <label><input type="checkbox" data-mesh-markers> Все метки размещений</label>
    <small data-mesh-stats role="status"></small>
    <p data-summary role="status">Чтение карты…</p>
    <small data-warning></small>
    <div class="mesh-name">Выберите объект</div>
    <div data-mesh-edit hidden>
      <div class="buttons"><button data-mode="move">Сдвиг</button><button data-mode="turn">Поворот</button><button data-mode="scale">Масштаб</button></div>
      <small>Тяните вдоль оси. Shift · точно, Ctrl · шаг, Esc · отменить. Правки сохраняются в этом браузере для текущей версии.</small>
      <output style="white-space:pre-wrap;font-size:11px"></output>
      <div class="buttons"><button data-undo>Отменить</button><button data-reset>Исходная поза</button></div>
    </div>
    <div class="mesh-details"></div>
    <button data-focus disabled>К объекту</button>
    <button data-glb hidden>Показать GLB 1:1</button>
    <small data-glb-info></small>
    <div data-nearby-tools hidden>
      <div class="buttons">
        <button data-nearby title="До 32 объектов текущей карты, включая выбранный. Фильтры поиска не применяются.">Показать рядом</button>
        <select data-nearby-radius aria-label="Радиус просмотра соседних моделей">
          <option value="3">3 м</option><option value="10" selected>10 м</option><option value="25">25 м</option>
        </select>
      </div>
      <small data-nearby-info aria-live="polite"></small>
    </div>
    <small data-results></small>
    <div class="mesh-list"></div>
    <div class="buttons"><button data-prev>Назад</button><button data-next>Далее</button></div>
    <details><summary data-missing></summary><ul class="mesh-packages"></ul></details>`;
  const get=s=>panel.querySelector(s);
  const map=tools.querySelector("[data-region]"),status=tools.querySelector("[data-status]");
  const pkg=tools.querySelector("[data-package]"),search=tools.querySelector("input");
  const canvas=root.querySelector("#scene-canvas");
  const layer=document.createElement("canvas");
  layer.className="mesh-markers";
  canvas.parentElement.append(layer);
  const ctx=layer.getContext("2d");
  const showMarkers=get("[data-mesh-markers]");
  showMarkers.onchange=draw;
  let pointer=null;
  let regions,all=[],located=[],rows=[],matches=[],markers=[],selected=null;
  let active=false,loading=false,matrix,page=0;
  const size=25;
  const queue=cmd=>{
    const q=globalThis.l2EditorCommands;
    if(q.length>=8){get("[data-warning]").textContent="Очередь занята. Откройте раздел заново.";return;}
    q.push(cmd);
  };
  const gizmo=mountMeshGizmo(panel,canvas,draw,(id,fallback)=>{
    if(!active)return;
    if(!id){select(fallback);return;}
    const i=all.findIndex(group=>group.some(r=>r.instanceId===id));
    if(i<0)return;
    if(rows!==all[i]||!matches.some(r=>r.instanceId===id)){
      map.value=String(i);changeRegion();
    }
    select(rows.find(r=>r.instanceId===id));
  });
  mountWorld(panel,gizmo.snapshot);
  const preview=mountPreview(panel,queue,()=>rows);
  function draw(){
    markers=[];
    if(!active||!matrix||!ctx||root.classList.contains("game"))return;
    const w=canvas.clientWidth,h=canvas.clientHeight,dpr=Math.min(2,devicePixelRatio);
    if(!w||!h)return;
    if(layer.width!==Math.round(w*dpr))layer.width=Math.round(w*dpr);
    if(layer.height!==Math.round(h*dpr))layer.height=Math.round(h*dpr);
    ctx.setTransform(dpr,0,0,dpr,0,0);
    ctx.clearRect(0,0,w,h);
    const project=projection(matrix,w,h);
    for(const row of matches){
      if(!row.point)continue;
      const p=project(row===selected?gizmo.point(row.instanceId)??row.point:row.point);
      if(!p||p[0]<0||p[0]>w||p[1]<0||p[1]>h)continue;
      markers.push({row,x:p[0],y:p[1],depth:p[2]});
    }
    const hover=pointer&&pickMarker(markers,...pointer);
    for(const found of [false,true]){
      ctx.beginPath();
      for(const m of markers)if(m.row.found===found&&
          (showMarkers.checked||m.row===selected||m.row===hover)){
        ctx.moveTo(m.x+2.6,m.y);ctx.arc(m.x,m.y,2.6,0,2*Math.PI);
      }
      ctx.lineWidth=1.4;ctx.strokeStyle="#10141c";ctx.stroke();
      ctx.fillStyle=colors[+found];ctx.fill();
    }
    const hit=markers.find(m=>m.row===selected);
    if(hit){
      ctx.beginPath();ctx.arc(hit.x,hit.y,10,0,2*Math.PI);
      ctx.lineWidth=5;ctx.strokeStyle="#121d28";ctx.stroke();
      ctx.lineWidth=2;ctx.strokeStyle="#fff";ctx.stroke();
    }
    gizmo.paint(ctx,matrix,w,h);
  }
  function results(){
    const start=page*size;
    const list=get(".mesh-list");
    list.replaceChildren();
    for(const row of matches.slice(start,start+size)){
      const b=document.createElement("button"),label=document.createElement("span");
      b.textContent="●";
      b.style.color=colors[+row.found];
      label.textContent="#"+row.actor.ref+" · "+(row.path||row.actor.name);
      label.style.color="#d7e2ee";
      b.title=label.textContent;
      b.setAttribute("aria-pressed",String(row===selected));
      b.append(label);
      b.onclick=()=>select(row);
      list.append(b);
    }
    get("[data-results]").textContent=matches.length?
      (start+1)+"–"+Math.min(start+size,matches.length)+" из "+matches.length:"Нет совпадений";
    get("[data-prev]").disabled=page===0;
    get("[data-next]").disabled=start+size>=matches.length;
  }
  function select(row){
    gizmo.choose(active?row?.instanceId:null);
    selected=row;
    preview.reset(row);
    const details=get(".mesh-details");
    get("[data-focus]").disabled=!row?.point;
    get(".mesh-name").textContent=row?row.actor.name+" · № "+row.actor.ref:"Выберите объект";
    details.textContent="";
    if(row){
      const {actor:a,mesh}=row;
      const show=v=>Array.isArray(v)?v.join(", "):v??"нет в записи";
      details.textContent=[
        row.path,labels[a.status]??a.status,a.error,
        "Ссылка StaticMesh "+show(a.meshRef),
        row.found?"Экспорт модели "+mesh.target.ref:"",
        "Location · UE "+show(a.location),
        row.point?"XYZ · м "+row.point.map(n=>n.toFixed(3)).join(", "):"",
        "Rotation "+show(a.rotation),"DrawScale "+show(a.drawScale),
        "DrawScale3D "+show(a.drawScale3D),"PrePivot "+show(a.prePivot),
        "StaticMeshInstance "+show(a.instanceRef)
      ].filter(Boolean).join("\n");
      page=Math.floor(matches.indexOf(row)/size);
    }
    results();draw();
  }
  function filter(){
    const q=search.value.trim().toLowerCase();
    matches=rows.filter(r=>(!pkg.value||r.pkg===pkg.value)&&r.search.includes(q)&&
      (status.value==="all"||r.found===(status.value==="found")));
    page=0;select(null);
  }
  function changeRegion(){
    const i=Number(map.value);
    if(!regions?.[i])return;
    rows=all[i];
    const s=regions[i].summary;
    get("[data-summary]").textContent="Объектов "+s.actors+" · ссылок на модели в исходнике "+s.resolved;
    const counts=new Map(),missing=new Map();
    for(const row of rows)if(row.pkg){
      counts.set(row.pkg,(counts.get(row.pkg)||0)+1);
      if(row.actor.status==="missing-package")missing.set(row.pkg,(missing.get(row.pkg)||0)+1);
    }
    pkg.replaceChildren(new Option("Все пакеты",""));
    for(const [name,n] of [...counts].sort())pkg.add(new Option(name+" · "+n,name));
    get("[data-missing]").textContent="Недостающие USX · "+missing.size;
    const list=get(".mesh-packages");list.replaceChildren();
    for(const [name,n] of [...missing].sort((a,b)=>b[1]-a[1])){
      const item=document.createElement("li");
      item.textContent=name+".usx · "+n;list.append(item);
    }
    status.value="all";search.value="";filter();
  }
  root.addEventListener("mesh-search",({detail})=>{
    const i=all.findIndex(group=>group.some(row=>row.path.toLowerCase()===detail.toLowerCase()));
    if(i<0)return;
    map.value=String(i);
    changeRegion();
    search.value=detail;
    filter();
    const row=matches.find(r=>r.path.toLowerCase()===detail.toLowerCase());
    if(row)select(row);
  });
  function focus(){
    if(!selected?.point)return;
    queue("static-focus:"+[...(gizmo.point(selected.instanceId)??selected.point),4].join(","));
    canvas.focus();
  }
  get("[data-focus]").onclick=focus;
  get("[data-prev]").onclick=()=>{page--;results();};
  get("[data-next]").onclick=()=>{page++;results();};
  map.onchange=changeRegion;
  tools.querySelector("[data-clear]").onclick=changeRegion;
  search.oninput=pkg.onchange=status.onchange=filter;
  canvas.addEventListener("pointermove",e=>{
    if(!active||document.pointerLockElement||root.classList.contains("game"))return;
    const r=canvas.getBoundingClientRect();
    const before=pointer&&pickMarker(markers,...pointer);
    pointer=[e.clientX-r.left,e.clientY-r.top];
    if(!showMarkers.checked&&pickMarker(markers,...pointer)!==before)draw();
  });
  canvas.addEventListener("pointerleave",()=>{
    if(pointer){pointer=null;draw();}
  });
  canvas.addEventListener("pointerdown",e=>{
    if(!active||e.button!==0||document.pointerLockElement||root.classList.contains("game"))return;
    const r=canvas.getBoundingClientRect();
    const x=e.clientX-r.left,y=e.clientY-r.top;
    const marker=pickMarker(markers,x,y);
    gizmo.down(e,x,y,showMarkers.checked||!marker?.found?marker:null);
  },true);
  canvas.addEventListener("dblclick",()=>{if(active&&!root.classList.contains("game"))focus();});
  window.addEventListener("l2-editor",({detail:{channel,value}})=>{
    if(!active)return;
    if(channel==="static-view"){matrix=JSON.parse(value);draw();}
    if(channel==="static-points"){
      const points=JSON.parse(value);
      if(points.length!==located.length){get("[data-warning]").textContent="Ошибка координат";return;}
      located.forEach((row,i)=>row.point=points[i]);
      select(selected);
    }
  });
  new ResizeObserver(draw).observe(canvas);
  let generation=0;
  window.addEventListener("l2-source-change",()=>{
    generation++;
    const visible=active;
    active=loading=false;
    regions=undefined;all=[];located=[];rows=[];matches=[];markers=[];page=0;
    map.replaceChildren();map.disabled=true;pkg.replaceChildren();
    search.value="";status.selectedIndex=0;
    get("[data-summary]").textContent="";
    get("[data-warning]").textContent="";
    get("[data-missing]").textContent="";
    get(".mesh-packages").replaceChildren();
    select(null);
    if(visible){
      queue("static-points:");
      activate(true);
    }
  });
  return activate;
  async function activate(visible){
    if(active===visible)return;
    active=visible;
    if(!active){gizmo.choose(null);matrix=null;pointer=null;preview.reset(null);queue("static-points:");return;}
    preview.refresh();
    if(loading)return;
    if(!regions){
      const requested=generation;
      loading=true;
      try{
        const res=await fetch("/static-mesh/inventory");
        if(!res.ok)throw Error(res.status===422?"Проверьте исходные UNR и журнал сервера":"Запустите L2 - Run Client в IDEA");
        const data=await res.json();
        if(generation!==requested)return;
        regions=data.regions;
        all=regions.map(rowsFor);
        located=all.flat().filter(r=>r.actor.location&&r.actor.levelIndex!==null);
        get("[data-warning]").textContent=data.warnings.join(" · ");
        regions.forEach((r,i)=>map.add(new Option(r.map.file,String(i))));
        map.disabled=false;
        changeRegion();
      }catch(err){if(generation===requested)get("[data-summary]").textContent=err.message;return;}
      finally{if(generation===requested)loading=false;}
    }
    if(active&&located.length)queue("static-points:"+located.map(r=>r.actor.location.join(",")).join(";"));
  };
}
