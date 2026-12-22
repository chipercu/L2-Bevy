import {projection} from "./bsp-selection.mjs";
import {mountWorld} from "./static-world.mjs";
import {mountPreview} from "./static-glb.mjs";

import {mountMeshGizmo,rowId} from "./mesh-gizmo.mjs";

const colors=["#ffb35d","#5ce0cb"];

export function rowsFor(region){
  const models=new Map(region.models.map(m=>[m.ref,m]));
  return region.actors.map(actor=>{
    const mesh=models.get(actor.meshRef);
    const path=mesh?.path??"";
    const found=["external","local"].includes(actor.status);
    return {instanceId:region.map?.file?rowId(region.map.file.slice(0,5),actor.ref):null,actor,mesh,path,found};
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
    <label><input type="checkbox" data-mesh-world checked> Модели на карте</label>
    <label><input type="checkbox" data-mesh-markers> Все метки размещений</label>
    <small data-mesh-stats role="status"></small>
    <p data-summary role="status">Чтение карты…</p>
    <small data-warning></small>

    <small>Щёлкните по модели на сцене. Двойной щелчок приближает камеру.</small>
    <details data-inspect><summary>Отдельный предпросмотр</summary><small>Скрывает сцену и показывает исходную модель или группу до 32 объектов. Радиус задаёт область поиска соседей. Локальные правки не учитываются.</small>    <button data-glb hidden>Показать GLB 1:1</button>
    <small data-glb-info></small>
    <div data-nearby-tools hidden>
      <div class="buttons">
        <button data-nearby title="До 32 объектов текущей карты, включая выбранный.">Показать рядом</button>
        <select data-nearby-radius aria-label="Радиус просмотра соседних моделей">
          <option value="3">3 м</option><option value="10" selected>10 м</option><option value="25">25 м</option>
        </select>
      </div>
      <small data-nearby-info aria-live="polite"></small>
    </div>
</details>`;
  panel.innerHTML=`
    <h3>Экземпляр на карте</h3>
    <div class="mesh-name">Выберите объект</div>
    <div data-mesh-edit hidden>
      <div data-fields></div>
      <output role="status"></output>
      <small>Enter · применить, Esc · отменить ввод. Правки сохраняются в этом браузере.</small>
      <button data-reset>Исходная поза</button>
    </div>
    <small data-place-info></small>
    <button data-focus disabled>К объекту</button>
`;
  const get=s=>panel.querySelector(s)??tools.querySelector(s);
  const canvas=root.querySelector("#scene-canvas");
  const layer=document.createElement("canvas");
  layer.className="mesh-markers";
  canvas.parentElement.append(layer);
  const ctx=layer.getContext("2d");
  const showMarkers=get("[data-mesh-markers]");
  showMarkers.onchange=draw;
  let regions,located=[],markers=[],selected=null;
  const placements=new Map();
  let active=false,loading=false,matrix;
  const queue=cmd=>{
    const q=globalThis.l2EditorCommands;
    if(q.length>=8){get("[data-warning]").textContent="Очередь занята. Откройте раздел заново.";return;}
    q.push(cmd);
  };
  const gizmo=mountMeshGizmo(panel,canvas,draw,(id,fallback)=>{
    if(!active)return;
    select(id?placements.get(id)?.row??null:fallback);
  });
  const sceneReady=mountWorld(tools,gizmo.snapshot);
  const preview=mountPreview(tools,queue,()=>placements.get(selected?.instanceId)?.group??[]);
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
    for(const row of showMarkers.checked?located:selected?[selected]:[]){
      if(!row.point)continue;
      const p=project(gizmo.point(row.instanceId)??row.point);
      if(!p||p[0]<0||p[0]>w||p[1]<0||p[1]>h)continue;
      markers.push({row,x:p[0],y:p[1],depth:p[2]});
    }
    for(const found of [false,true]){
      ctx.beginPath();
      for(const m of markers)if(m.row.found===found&&
          (showMarkers.checked||m.row===selected)){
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
  function select(row){
    gizmo.choose(active?row?.instanceId:null);
    selected=row;
    preview.reset(row);
    const details=get("[data-place-info]");
    get("[data-focus]").disabled=!row?.point;
    get(".mesh-name").textContent=row?row.actor.name+" · № "+row.actor.ref:"Выберите объект";
    details.textContent="";
    if(row){
      details.textContent=row.point&&gizmo.point(row.instanceId)?"":row.actor.error||"Размещение недоступно для правки. Проверьте слой моделей и привязку.";
    }
    draw();
  }
  function focus(){
    if(!selected?.point)return;
    queue("static-focus:"+[...(gizmo.point(selected.instanceId)??selected.point),4].join(","));
    canvas.focus();
  }
  get("[data-focus]").onclick=focus;
  canvas.addEventListener("pointerdown",e=>{
    if(!active||e.button!==0||document.pointerLockElement||root.classList.contains("game"))return;
    const r=canvas.getBoundingClientRect();
    const x=e.clientX-r.left,y=e.clientY-r.top;
    const marker=pickMarker(markers,x,y);
    gizmo.down(e,x,y,showMarkers.checked?marker:null);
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
    regions=undefined;located=[];markers=[];placements.clear();
    get("[data-summary]").textContent=get("[data-warning]").textContent="";
    select(null);
    if(visible){
      queue("static-points:");
      activate(true);
    }
  });
  return Object.assign(activate,{gizmo,sceneReady});
  async function activate(visible){
    if(active===visible)return;
    active=visible;
    if(!active){gizmo.choose(null);matrix=null;preview.reset(null);queue("static-points:");return;}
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
        const all=regions.map(rowsFor);
        for(const group of all)for(const row of group)placements.set(row.instanceId,{row,group});
        located=all.flat().filter(r=>r.actor.location&&r.actor.levelIndex!==null);
        get("[data-warning]").textContent=data.warnings.join(" · ");
        get("[data-summary]").textContent="";
      }catch(err){if(generation===requested)get("[data-summary]").textContent=err.message;return;}
      finally{if(generation===requested)loading=false;}
    }
    if(active&&located.length)queue("static-points:"+located.map(r=>r.actor.location.join(",")).join(";"));
  };
}
