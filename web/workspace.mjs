import {mountCharacter} from "./character.mjs";
import {mountLights} from "./light-editor.mjs";
import {mediaBrowser,packageTable} from "./media-browser.mjs";
import {modelStudio} from "./model-studio.mjs";
import {showSequence} from "./texture-sequence.mjs";
import {mountContent} from "./content-browser.mjs";
import {catalogSnapshot} from "./asset-compiler.mjs";
import {materialStudio} from "./material-studio.mjs";
import {showGraph} from "./material-graph.mjs";

const paths={
  settings:"M3 6H8M12 6H21M3 12H14M18 12H21M3 18H6M10 18H21M12 6A2 2 0 1 1 8 6A2 2 0 1 1 12 6M18 12A2 2 0 1 1 14 12A2 2 0 1 1 18 12M10 18A2 2 0 1 1 6 18A2 2 0 1 1 10 18",
  "world": "M22 12A10 10 0 1 1 2 12A10 10 0 1 1 22 12M2 12H22M12 2C5 9 5 15 12 22C19 15 19 9 12 2Z",
  "box": "M12 2L22 7V17L12 22L2 17V7ZM2 7L12 12L22 7M12 12V22",
  "layers": "M12 3L22 8L12 13L2 8ZM2 12L12 17L22 12M2 16L12 21L22 16",
  "tree": "M12 3V8M4 12V8H20V12M2 12H7V17H2ZM17 12H22V17H17ZM9 2H15V6H9Z",
  "folder": "M2 5H10L12 8H22V20H2ZM2 10H22",
  "search": "M17 10A7 7 0 1 1 3 10A7 7 0 1 1 17 10M15 15L21 21",
  "eye": "M2 12Q12 -3 22 12Q12 27 2 12ZM15 12A3 3 0 1 1 9 12A3 3 0 1 1 15 12",
  "off": "M2 2L22 22M5 6Q12 1 22 12L19 15M16 18Q8 22 2 12L4 9",
  "terrain": "M1 19L9 5L15 14L18 10L23 19ZM6 10L10 12L12 10",
  "bsp": "M2 4H22V20H2ZM2 9H22M2 15H22M8 4V9M16 9V15M9 15V20",
  "leaf": "M4 19C-2 3 16 7 20 2C23 14 15 24 4 19ZM2 22L15 10",
  "drop": "M12 2Q5 12 5 15A7 7 0 1 0 19 15Q19 12 12 2Z",
  "sun": "M17 12A5 5 0 1 1 7 12A5 5 0 1 1 17 12M12 1V4M12 20V23M1 12H4M20 12H23M4 4L6 6M18 18L20 20M4 20L6 18M18 6L20 4",
  "light": "M9 18Q9 16 7 14A7 7 0 1 1 17 14Q15 16 15 18ZM10 21H14",
  "sound": "M2 10V14M6 6V18M10 2V22M14 8V16M18 5V19M22 10V14",
  "material": "M22 12A10 10 0 1 1 2 12A10 10 0 1 1 22 12M3 16C11 17 18 11 17 4M7 20Q17 18 21 9",
  "texture": "M3 3H21V21H3ZM3 9H21M3 15H21M9 3V21M15 3V21M3 3L9 9M9 15L15 9M15 15L21 21",
  "anim": "M12 3L21 12L12 21L3 12ZM10 9L15 12L10 15Z",
  "bone": "M6 14L14 6C12 1 19 1 19 5C24 5 23 12 18 10L10 18C12 23 5 23 5 19C0 19 1 12 6 14Z",
  "play": "M6 4L20 12L6 20Z",
  "reset": "M4 12A8 8 0 1 1 6 18M4 5V12H11",
  "move": "M12 2V22M2 12H22M9 5L12 2L15 5M19 9L22 12L19 15M9 19L12 22L15 19M5 9L2 12L5 15",
  "rotate": "M21 12A9 9 0 1 1 17 5M21 3V10H14M12 10V14M10 12H14",
  "scale": "M3 12V21H12V12ZM13 3H21V11M21 3L10 14M3 8V3H8M21 16V21H16",
  "focus": "M3 9V3H9M15 3H21V9M21 15V21H15M9 21H3V15M9 9H15V15H9Z",
  "inspect": "M3 6H8M12 6H21M8 4H12V8H8ZM3 12H14M18 12H21M14 10H18V14H14ZM3 18H6M10 18H21M6 16H10V20H6Z",
  "save": "M4 3H17L21 7V21H3V3ZM8 3V9H16V3M7 21V14H17V21",
  "import": "M12 2V15M6 9L12 15L18 9M3 15V21H21V15",
  "archive": "M3 7H21V21H3ZM2 3H22V7H2ZM9 11H15",
  "terminal": "M3 4H21V20H3ZM7 9L10 12L7 15M13 15H17",
  "perf": "M2 13H7L10 5L14 19L17 11H22",
  "tools": "M14 9L20 3Q24 11 16 13L8 21A3 3 0 0 1 3 16L11 8Q12 1 17 2L13 6Z",
  "undo": "M9 4L3 10L9 16M4 10H14Q21 10 21 19",
  "redo": "M15 4L21 10L15 16M20 10H10Q3 10 3 19",
  "time": "M22 12A10 10 0 1 1 2 12A10 10 0 1 1 22 12M12 6V12L16 14",
  "graph": "M2 4H8V10H2ZM16 14H22V20H16ZM8 7H12V17H16"
};
const icon=id=>'<svg aria-hidden="true" viewBox="0 0 24 24"><path d="'+paths[id]+'"/></svg>';
const button=(type,id,key,label,compact=false)=>
  '<button type="button" data-'+type+'="'+id+'" title="'+label+'" aria-label="'+label+'">'+
  icon(key)+(compact?'':'<span>'+label+'</span>')+'</button>';
const pages=[
  ["world","world","Мир"],["animation","anim","Анимации"],["material","material","Материалы и текстуры"],
  ["sound","sound","Звук"],["light","sun","Окружение"],["model","box","Static Mesh"]
];
const docks=[
  ["assets","folder","Ресурсы"],["compiler","import","Импорт"],["console","terminal","Консоль"],
  ["performance","perf","Производительность"],["startup","time","Загрузка"]
];
export function workspaceHeader(){
  return '<strong><svg width="29" height="31" viewBox="0 0 30 32"><path fill="#65e0c8" d="M1 8L15 0L29 8L23 11.5L15 7L7 11.5V20.5L15 25V32L1 24Z"/><path fill="#98b4ff" d="M29 10V24L17 31V24L23 20.5V13.5Z"/><path fill="#bbf5ee" d="M10 13L15 10L20 13V19L15 22L10 19Z"/></svg>L2 World Editor</strong>'+
    '<nav>'+pages.map(p=>button("page",...p)).join("")+'</nav>'+button("editor-settings","open","settings","Настройки редактора",true);
}
export function dockHeader(){
  return '<nav>'+docks.map(d=>button("bottom",...d)).join("")+'</nav>'+
    '<section id="asset-browser"></section><section id="editor-console" hidden><pre></pre></section>';
}

const categories=[
  ["all","folder","Все ресурсы"],["model","box","Модели GLB"],["material","material","Материалы"],
  ["texture","texture","Текстуры"],["animation","anim","Анимации"],
  ["sound","sound","Звуки"],["source","archive","Исходники"]
];
export function matchesAsset(asset,category,query,folder=""){
  const source=asset.kind!=null&&asset.bytes!=null&&["source","animation","sound"].includes(asset.group);
  return (category==="all"||asset.group===category||(category==="source"&&!!source))&&
    (!folder||!!source&&asset.name.startsWith(folder+"/"))&&
    asset.name.toLowerCase().includes(query.trim().toLowerCase());
}
export function materialsOf(catalog){
  const refs=new Map();
  for(const entry of Object.values(catalog)){
    if(!Number.isInteger(entry.material))continue;
    const row=refs.get(entry.material)??{...entry,uses:0,group:"material",name:entry.name||"№ "+entry.material};
    row.uses++;
    refs.set(entry.material,row);
  }
  return [...refs.values()];
}
const url=m=>"/assets/bsp-local/"+m.material+".png";
export function skyTime(hour){
  const minutes=Math.round(hour*60);
  return [Math.floor(minutes/60),minutes%60].map(n=>String(n).padStart(2,"0")).join(":");
}
function textNode(tag,text,cls){
  const el=document.createElement(tag);
  el.textContent=text;
  if(cls)el.className=cls;
  return el;
}
function thumb(m){
  const image=new Image();
  image.alt=m.name;
  image.loading="lazy";
  image.src=url(m);
  return image;
}

const canInspect=file=>/\.(u|utx|usx|unr|uax|ukx)$/i.test(file);
export function packagesFor(sources,objectPath){
  const stem=objectPath.split(".")[0].toLowerCase();
  return sources.filter(s=>canInspect(s.name)&&s.name.split("/").at(-1).replace(/\.[^.]+$/,"").toLowerCase()===stem);
}

function mountPackageViewer(root,sources){
  const dialog=document.createElement("dialog");
  dialog.className="editor-settings package-viewer";
  dialog.setAttribute("aria-labelledby","package-title");
  dialog.innerHTML='<div class="settings-title"><button data-back hidden>← Назад</button><h2 id="package-title"></h2>'+
    '<button data-close aria-label="Закрыть">×</button></div><small data-summary></small>'+
    '<div class="package-tabs"><button data-table="exports">Объекты</button><button data-table="imports">Ссылки</button>'+
    '<input type="search" aria-label="Поиск в пакете" placeholder="Имя или класс…"></div>'+
    '<div role="status"></div><div class="package-rows"></div>';
  root.append(dialog);
  const get=s=>dialog.querySelector(s);
  const rows=get(".package-rows"),note=get('[role="status"]'),query=get("input");
  const back=get("[data-back]"),tabs=[...dialog.querySelectorAll("[data-table]")];
  let current,mode,request,history=[];
  const classOf=r=>r.classPath??r.classPackage+"."+r.className;
  const viewer=textNode("div","","object-preview");
  dialog.append(viewer);
  const supports=r=>["Engine.Texture","Engine.Shader","Engine.Combiner","Engine.FinalBlend"].includes(r?.classPath);
  const trail=[];
  function showList(){
    viewer.replaceChildren();
    rows.hidden=false;
    get(".package-tabs").hidden=false;
    back.hidden=!history.length;
  }
  function showTexture(r,meta,bytes,channel){
    const {format,width,height,levels,level}=meta;
    if(bytes.length!==width*height*4)throw Error("Некорректный размер изображения");
    const controls=textNode("div","","package-tabs");
    controls.append(textNode("strong",format+" · "+width+" × "+height));
    const select=document.createElement("select");
    select.ariaLabel="Уровень детализации";
    for(let i=0;i<levels;i++)select.add(new Option("Mip "+i,String(i),false,i===level));
    select.onchange=()=>preview(r,Number(select.value),channel);
    controls.append(select);
    const canvas=document.createElement("canvas");
    canvas.width=width;
    canvas.height=height;
    canvas.ariaLabel=meta.path;
    const ctx=canvas.getContext("2d");
    function draw(index){
      channel=index;
      const pixels=new Uint8ClampedArray(bytes);
      if(index>=0)for(let i=0;i<pixels.length;i+=4){
        pixels[i]=pixels[i+1]=pixels[i+2]=bytes[i+index];
        pixels[i+3]=255;
      }
      ctx.putImageData(new ImageData(pixels,width,height),0,0);
      for(const b of controls.querySelectorAll("button"))b.setAttribute("aria-pressed",Number(b.dataset.channel)===index);
    }
    for(const [i,name] of ["RGBA","R","G","B","A"].entries()){
      const b=textNode("button",name);
      b.dataset.channel=i-1;
      b.onclick=()=>draw(i-1);
      controls.append(b);
    }
    draw(channel);
    viewer.append(controls,canvas);
  }
  function showMaterial(fields){
    const {table}=current;
    viewer.append(textNode("small","Сохранённые ссылки и логические свойства материала"));
    for(const {name,ref,value} of fields){
      const line=textNode("div","","material-field");
      line.append(textNode("strong",name));
      if(ref===undefined)line.append(textNode("span",value?"Да":"Нет"));
      else if(!ref)line.append(textNode("span","Не назначено"));
      else{
        const target=ref>0?table.exports[ref-1]:table.imports[-ref-1];
        const link=textNode(supports(target)?"button":"span",target.path+" · № "+ref);
        if(supports(target)){
          link.dataset.ref=ref;
          link.onclick=()=>visit(target);
        }
        line.append(link);
      }
      viewer.append(line);
    }
    if(!fields.length)viewer.append(textNode("p","Таких свойств в объекте нет"));
  }
  function visit(r){
    if(trail.some(t=>t.ref===r.ref)){note.textContent="Циклическая ссылка на "+r.path;return;}
    trail.push(r);
    preview(r);
  }
  async function preview(r,level=0,channel=-1){
    const {asset,token}=current;
    request?.abort();
    request=new AbortController();
    const {signal}=request;
    rows.hidden=true;
    get(".package-tabs").hidden=true;
    back.hidden=false;
    viewer.replaceChildren();
    note.textContent="Читаю "+r.path+"…";
    try{
      const res=await fetch("/asset-compiler/preview",{method:"POST",signal,
        headers:{"Content-Type":"application/json","X-L2-Token":token,"X-L2-Catalog":asset.catalogId},
        body:JSON.stringify({file:asset.name,ref:r.ref,level})});
      if(!res.ok)throw Error((await res.json()).error||"Объект недоступен");
      const data=new Uint8Array(await res.arrayBuffer());
      if(signal.aborted)return;
      const end=data.indexOf(10);
      if(end<0)throw Error("Нет описания объекта");
      const meta=JSON.parse(new TextDecoder().decode(data.subarray(0,end)));
      if(meta.path!==r.path)throw Error("Объект изменился. Откройте пакет заново.");
      note.textContent=r.path+" · "+r.classPath;
      if(meta.fields)showMaterial(meta.fields);
      else showTexture(r,meta,data.subarray(end+1),channel);
    }catch(e){if(!signal.aborted)note.textContent=e.message;}
  }

  function render(){
    if(!current)return;
    const {table}=current;
    const term=query.value.trim().toLowerCase();
    const found=table[mode].filter(r=>!term||r.path.toLowerCase().includes(term)||classOf(r).toLowerCase().includes(term));
    note.textContent="Найдено "+found.length;
    rows.replaceChildren();
    for(const tab of tabs){
      const id=tab.dataset.table;
      tab.textContent=(id==="exports"?"Объекты · ":"Ссылки · ")+table[id].length;
      tab.setAttribute("aria-pressed",id===mode);
    }
    let start=0;
    function more(){
      for(const r of found.slice(start,start+80)){
        const row=textNode("div","","package-row");
        row.dataset.ref=r.ref;
        row.append(textNode("small","№ "+r.ref),textNode("span",r.path),textNode("code",classOf(r)));
        if(mode==="exports"){
          if(supports(r)){
            const view=textNode("button",r.classPath==="Engine.Texture"?"Просмотр":"Свойства");
            view.dataset.preview=r.ref;
            view.onclick=()=>visit(r);
            row.append(view);
          }else row.append(textNode("small",r.size.toLocaleString("ru")+" Б"));
          row.title="Смещение "+r.offset+" · Владелец "+r.outer+" · Класс "+r.classRef;
          if(table.lookup===r.ref)row.classList.add("linked");
        }else{
          const go=textNode("button","Открыть →");
          go.onclick=()=>{
            const candidates=packagesFor(sources(),r.path);
            if(candidates.length!==1){
              note.textContent=candidates.length?"Найдено несколько пакетов с этим именем":"Пакет отсутствует в каталоге";
              return;
            }
            history.push({asset:current.asset,mode,term:query.value});
            open(candidates[0],r.outer===0&&r.className.toLowerCase()==="package"?[]:[r.path,classOf(r)]);
          };
          row.append(go);
        }
        rows.append(row);
      }
      start+=80;
      if(start<found.length){
        const next=textNode("button","Ещё…");
        next.onclick=()=>{next.remove();more();};
        rows.append(next);
      }
    }
    more();
    rows.scrollTop=0;
  }
  async function open(asset,lookup=[],restore={}){
    const controller=new AbortController();
    request?.abort();request=controller;
    const {signal}=controller;
    current=null;
    if(!dialog.open)dialog.showModal();
    back.hidden=!history.length;
    get("h2").textContent=asset.name;
    get("[data-summary]").textContent="";
    rows.replaceChildren();get(".package-tabs").hidden=true;
    note.textContent="Читаю таблицы пакета…";
    try{
      const {table,token}=await packageTable(asset,lookup,signal);
      if(signal.aborted)return;
      current={asset,table,token};
      mode=restore.mode??"exports";
      query.value=restore.term??(lookup[0]||"");
      get("[data-summary]").textContent="Версия "+table.version+" / "+table.license+" · Имен "+table.nameCount+" · "+asset.bytes.toLocaleString("ru")+" Б";
      get(".package-tabs").hidden=false;
      render();
      if(table.lookup)note.textContent=({
        "ambiguous-object":"Совпадают несколько объектов",
        "missing-object":"Объект не найден",
        "unverified-class":"Класс не совпадает. Наследование не проверено"
      })[table.lookup]??"Ссылка подтверждена · объект № "+table.lookup;
    }catch(e){if(!signal.aborted)note.textContent=e.message;}
  }
  for(const tab of tabs)tab.onclick=()=>{mode=tab.dataset.table;query.value="";render();};
  query.oninput=render;
  back.onclick=()=>{
    if(trail.length){
      request?.abort();
      trail.pop();
      if(trail.length)preview(trail.at(-1));
      else {showList();note.textContent="Объекты пакета · "+current.table.exports.length;}
      return;
    }
    const prev=history.pop();
    if(prev)open(prev.asset,[],prev);
  };
  get("[data-close]").onclick=()=>dialog.close();
  dialog.onclose=()=>{request?.abort();current=null;history=[];trail.length=0;showList();rows.replaceChildren();};
  window.addEventListener("l2-source-change",()=>dialog.close());
  return asset=>open(asset);
}

export function mountWorkspace({root,header,left,right,bspTools,bspPanel,nav,bottom,select,chooseBottom,mesh,sceneReady}){
  const find=s=>root.querySelector(s);
  const log=msg=>{
    const output=find("#editor-console pre");
    output.textContent=(new Date().toLocaleTimeString()+"  "+msg+"\n"+output.textContent).slice(0,12000);
  };
  window.addEventListener("error",e=>{if(e.message)log(e.message);});
  window.addEventListener("unhandledrejection",e=>log(e.reason?.message||String(e.reason)));
  const toolbar=document.createElement("div");
  toolbar.className="editor-tools";
  const actions=[
    ["save","save","Сохранить и собрать BSP · Ctrl+S"],["undo","undo","Отменить · Ctrl+Z"],
    ["redo","redo","Повторить · Ctrl+Shift+Z"],["move","move","Перемещение · G"],
    ["rotate","rotate","Поворот · R"],["scale","scale","Масштаб · S"]
  ];
  const original=[...nav.querySelectorAll("[data-tab]")];
  for(const b of original){
    const [i,label]={terrain:["terrain","Рельеф"],streaming:["layers","Диагностика"],
      "bsp-edit":["bsp","BSP"],"static-mesh":["box","Static Mesh"]}[b.dataset.tab];
    b.title=b.ariaLabel=label;
    b.innerHTML=icon(i);
  }
  toolbar.innerHTML=actions.map(a=>button("action",...a,true)).join("")+
    '<select aria-label="Выделение BSP" id="pick-mode"></select><i></i>';
  toolbar.append(nav);
  toolbar.insertAdjacentHTML("beforeend",'<small id="scene-hint"></small><div class="spacer"></div>'+
    '<button id="editor-hide" aria-label="Обзор" title="Развернуть сцену · F2">'+icon("focus")+'<span>Обзор · F2</span></button>'+
    button("action","import","import","Импорт"));
  header.after(toolbar);
  const closeCharacter=mountCharacter(root,toolbar);
  const mode=find("#pick-mode");
  for(const b of bspTools.querySelectorAll("[data-mode]")){
    mode.add(new Option(b.textContent.slice(1)+" · "+b.textContent[0],b.dataset.mode));
  }
  mode.onchange=()=>bspTools.querySelector('[data-mode="'+mode.value+'"]').click();
  const sync=()=>{
    const active=root.dataset.section==="bsp-edit";
    const lamps=root.dataset.section==="world-light";
    for(const [id,,title] of actions){
      const b=find('[data-action="'+id+'"]');
      const op=bspTools.querySelector('[data-op="'+id+'"]');
      const src=op||bspPanel.querySelector('[data-edit="'+id+'"]');
      b.title=b.ariaLabel=lamps?({save:"Сохранить свет · Ctrl+S",scale:"Радиус · R"})[id]??title:title;
      if(root.dataset.section==="static-mesh"){
        b.disabled=!mesh.enabled(id);
        if(op)b.setAttribute("aria-pressed",String(mesh.pressed(id)));
        if(id==="save")b.title=b.ariaLabel="Правки сохраняются автоматически в браузере";
        continue;
      }
      if(lamps){
        b.disabled=!worldLights.enabled(id);
        if(op)b.setAttribute("aria-pressed",worldLights.pressed(id));
        continue;
      }
      b.disabled=!active||src.matches(":disabled");
      if(op)b.setAttribute("aria-pressed",op.getAttribute("aria-pressed"));
    }
    mode.disabled=!active||bspPanel.dataset.ready!=="true";
    mode.value=bspTools.querySelector('[data-mode][aria-pressed="true"]').dataset.mode;
    find("#scene-hint").textContent=active?bspPanel.querySelector(".edit-count").textContent:"";
    const selected=bspPanel.querySelector(".edit-hit");
    const info=find(".selection-tag");
    info.textContent=selected.textContent;
    info.hidden=!active||selected.textContent==="Нет выбора"||!selected.textContent;
  };
  root.addEventListener("bsp-state",sync);
  root.addEventListener("mesh-state",sync);
  const tag=textNode("span","","selection-tag");
  find("#scene").append(tag);
  toolbar.onclick=e=>{
    const id=e.target.closest("[data-action]")?.dataset.action;
    if(id==="import")return chooseBottom("compiler");
    if(id&&root.dataset.section==="static-mesh")return mesh.action(id);
    if(id&&root.dataset.section==="world-light")return worldLights.action(id);
    if(id){
      (bspTools.querySelector('[data-op="'+id+'"]')||bspPanel.querySelector('[data-edit="'+id+'"]')).click();
      sync();
    }
  };
  bspTools.addEventListener("click",sync);
  bspPanel.addEventListener("change",sync);
  const tree=document.createElement("div");
  tree.className="world-tree";
  tree.innerHTML='<strong>'+icon("world")+' Регион 17_22</strong>'+
    button("branch","terrain","terrain","Рельеф")+
    button("branch","bsp-edit","bsp","BSP · Поверхности")+
    '<details class="brushes"><summary>Кисти BSP</summary><input type="search" placeholder="Номер кисти"><div></div></details>'+
    button("branch","static-mesh","box","Статические модели")+
    button("branch","world-light","light","Освещение")+
    button("branch","streaming","layers","Диагностика")+
    '<details><summary>17_23</summary>'+button("branch","terrain","terrain","Рельеф")+
    button("branch","region23","box","Статические модели")+'</details>';
  left.querySelector("h3").after(tree);
  const worldLights=mountLights(root,right,sync);
  const light=document.createElement("section");
  light.dataset.panel="light";
  light.innerHTML='<h3>Окружение</h3><small>Предпросмотр в мире · настройки до перезапуска</small>';
  const groups=["Сутки","Облака и туман","Освещение","Тени и фонари"];
  const controls=[
    ["hour","Время",13,24,1/60,0],
    ["sun","Солнце, лк",10000,40000,100,2],
    ["fill","Рассеянный свет",300,1200,10,2],
    ["moon","Луна",1,2,0.05,0],
    ["clouds","Плотность облаков",0.75,2,0.05,1],
    ["wind","Скорость облаков",1,5,0.1,1],
    ["fog","Дальность тумана, м",650,2000,10,1],
    ["lamps","Яркость фонарей",1,3,0.05,3],
    ["shadows","Тени от солнца и луны",0,1,1,3],
    ["occlusion","Тени фонарей от BSP",1,1,1,3],
  ];
  const ranges=[];
  const fields=groups.map((name,i)=>{
    const group=textNode("div");
    group.dataset.envGroup=i;light.append(group);
    return group;
  });
  const clock=textNode("h3");
  fields[0].append(clock);
  let skyTimer;
  const playSky=textNode("button","Запустить сутки · 2 мин");
  playSky.dataset.skyPlay="";
  function pauseSky(){
    clearInterval(skyTimer);skyTimer=undefined;
    playSky.textContent="Запустить сутки · 2 мин";
  }
  playSky.onclick=()=>{
    if(skyTimer){pauseSky();return;}
    const begin=performance.now(),hour=+ranges[0].input.value;
    playSky.textContent="Пауза";
    skyTimer=setInterval(()=>{
      ranges[0].input.value=(hour+(performance.now()-begin)/5000)%24;
      applySky();
    },100);
  };
  function applySky(){
    const values=ranges.map(({input,output},i)=>{
      const n=input.type==="checkbox"?Number(input.checked):Number(input.value);
      output.value=i===0?"":i===6&&!n?"Выкл.":i>=8?"":String(Math.round(n*100)/100);
      return n;
    });
    clock.textContent=skyTime(values[0]);
    for(const b of sectionDock.querySelectorAll("[data-hour]"))b.setAttribute("aria-selected",Math.abs(+b.dataset.hour-values[0])<0.001);
    const q=globalThis.l2EditorCommands;
    const idx=q.findIndex(c=>c.startsWith("environment:"));
    const message="environment:"+values.join(",");
    if(idx<0)q.push(message);else q[idx]=message;
  }
  for(const [name,label,initial,max,step,group] of controls){
    const line=textNode("label",label);
    const input=document.createElement("input"),output=document.createElement("output");
    input.dataset.environment=name;
    input.type=name==="shadows"||name==="occlusion"?"checkbox":"range";
    input.checked=input.type==="checkbox"&&!!initial;
    input.min=0;input.max=max;input.step=step;input.value=initial;
    line.append(input,output);fields[group].append(line);
    input.oninput=()=>{if(name==="hour")pauseSky();applySky();};ranges.push({input,output});
  }
  fields[0].append(playSky,textNode("small",globalThis.l2HasEnvironment?"SkyLevel · небо из Content":"Доступно только базовое небо. Подготовьте ресурсы окружения."));
  fields[1].append(textNode("small","Нулевая дальность отключает туман."));
  fields[3].append(textNode("small","До 24 ближайших источников. После перемещения фонаря редактор обновляет его карту теней."));
  const reset=textNode("button","Сбросить окружение");
  reset.onclick=()=>{
    pauseSky();
    ranges.forEach(({input},i)=>{input.value=controls[i][2];input.checked=input.type==="checkbox"&&!!controls[i][2];});
    applySky();
  };
  light.append(reset);
  right.append(light);
  const inspector=document.createElement("section");
  inspector.dataset.panel="asset";
  right.append(inspector);
  const view=document.createElement("div");
  view.className="asset-view";
  find("#scene").append(view);
  const browser=find("#asset-browser");
  let page="world",models=[],sources=[],materials=[],selected,brushes=[],scanError="";
  let modelNote="Загрузка каталога моделей…";
  const modelView=modelStudio({view,inspector,registry:()=>registryNodes,
    open:id=>{
      const item=items().find(a=>[a.node?.id,a.imageAsset,a.entry?.id].includes(id));
      if(item)openAsset(item,item.group,true);
    }});
  const viewPackage=mountPackageViewer(root,()=>sources);
  let materialNodes=[],registryNodes=new Map();
  const studio=materialStudio({root,view,inspector,models:()=>models,registry:()=>registryNodes,catalog:()=>sources[0]?.catalogId,
    activate:edit=>{if(!edit)selected=undefined;page="material";section("asset");chooseBottom("assets");if(!edit)category("material");},
    refresh:()=>{library();content.update();},category:id=>category(id,true)});
  const content=mountContent(browser,{categories,items,modelNote:()=>modelNote,registry:()=>registryNodes,chooseBottom,choose:(a,id)=>{
      if(!studio.close())return false;
      openAsset(a,id,true);
    },
    inspect:viewPackage,canInspect,icon,thumb,studio,reload,log});
  const {category,library}=content;
  const resourceSide=textNode("div",null,"section-side");
  left.append(resourceSide);
  const sectionDock=textNode("div",null,"section-dock");
  browser.append(sectionDock);
  const caption=textNode("strong",null,"section-caption");
  toolbar.prepend(caption);
  const title=left.querySelector("h3");
  const media=mediaBrowser({side:resourceSide,dock:sectionDock,view,inspector,files:()=>sources,
    icon,inspect:viewPackage,chooseBottom,reload});
  let lastWorld="bsp-edit",activeLight=0;
  function lights(){
    const list=textNode("div",null,"world-tree"),cards=textNode("div",null,"asset-grid");
    resourceSide.replaceChildren(list);
    sectionDock.replaceChildren(cards);
    function pick(index){
      activeLight=index;
      light.querySelector("h3").textContent=groups[index];
      fields.forEach((group,i)=>group.hidden=index!==i);
      Array.from(list.children).forEach((b,i)=>b.setAttribute("aria-selected",i===index));
    }
    groups.forEach((group,i)=>{
      const b=textNode("button");
      b.innerHTML=icon(i>1?"light":"sun");
      b.append(textNode("span",group));
      b.dataset.skyGroup=i;
      b.onclick=()=>pick(i);
      list.append(b);
    });
    for(const [hour,name,top,base] of [
      [5.5,"Предрассвет","#192345","#e48c76"],[6.5,"Рассвет","#596c98","#ffc17d"],
      [9,"Утро","#648ccc","#d4e9ef"],[13,"День","#397bc5","#d1eaff"],
      [17.75,"Закат","#886b91","#ff995f"],[19,"Сумерки","#303460","#bf7671"],
      [0,"Ночь","#060b22","#354d77"]]){
      const b=textNode("button");
      b.dataset.hour=hour;
      const strip=textNode("div",null,"sky-strip");
      strip.style.background="linear-gradient("+top+","+base+")";
      b.append(strip,textNode("span",name),textNode("small",skyTime(hour)));
      b.onclick=()=>{pauseSky();pick(0);ranges[0].input.value=hour;applySky();};
      cards.append(b);
    }
    pick(activeLight);
    applySky();
  }
  function panels(){
    const mode=page==="texture"?"material":page;
    const changed=root.dataset.workspace!==mode;
    if(!changed)return;
    closeCharacter();
    if(root.dataset.workspace==="light")pauseSky();
    if(root.dataset.workspace==="model")modelView.close();
    media.stop();
    root.dataset.workspace=mode;
    const label=pages.find(([key])=>key===mode)[2];
    const world=mode==="world";
    title.textContent=world?"Иерархия мира":mode==="light"?"Окружение":label;
    caption.textContent=({animation:"Пакеты анимаций · UKX",sound:"Звук, речь и музыка",model:"Модели из Content",material:"Библиотека Content",light:"Время суток"})[mode]??label;
    caption.hidden=world;tree.hidden=!world;resourceSide.hidden=world;
    sectionDock.hidden=world||mode==="material"||mode==="model";
    content.scope(mode,resourceSide,selected);
    if(!world)chooseBottom("assets");
    if(mode==="model"&&!selected)modelView.show(null,modelNote);
    if(mode==="light")lights();
    if(["animation","sound"].includes(mode))media.show(mode,selected?.group===mode?selected:null);
  }
  function items(){
    const imported=[...registryNodes.values()].filter(a=>a.kind==="texture")
      .map(a=>({name:a.path,group:"texture",...(a.surface?.digest?{imageAsset:a.id}:{node:a})}));
    return [...studio.items(),...models,...materials,...materialNodes,...imported,...materials.filter(m=>m.size).map(m=>({...m,group:"texture"})),...sources];
  }
  let loadId=0;
  async function reload(){
    const id=++loadId;
    // Prioritize the scene over the library on first open. A missing or
    // invalid manifest also settles refresh(), keeping import accessible.
    if(id===1){
      await sceneReady;
      if(id!==loadId)return;
    }
    const [glbs,index]=await Promise.allSettled([catalogSnapshot(),fetch("/asset-compiler/sources",{cache:"no-store"}).then(async r=>{
      if(!r.ok)throw Error("Каталог недоступен. Проверьте источник в настройках редактора и запуск L2 - Run Client.");
      const catalogId=r.headers.get("X-L2-Catalog");
      return (await r.json()).map(a=>({...a,catalogId}));
    })]);
    if(id!==loadId)return;
    models=glbs.status==="fulfilled"?glbs.value.models.map(m=>({...m,name:m.path,group:"model"})):[];
    modelNote=glbs.status==="rejected"?glbs.reason.message:
      models.length?"":"В Content пока нет моделей. Откройте «Импорт» для подготовки Static Mesh.";
    if(glbs.status==="rejected")log(glbs.reason.message);
    registryNodes=new Map((glbs.value?.registry?.assets??[]).map(a=>[a.id,a]));
    materialNodes=[...registryNodes.values()].filter(a=>["material","unsupported"].includes(a.kind))
      .map(node=>({name:node.path,group:"material",node}));
    scanError=index.status==="rejected"?index.reason.message:"";
    sources=scanError?[]:index.value.map(m=>({...m,group:["animation","sound"].includes(m.kind)?m.kind:"source"}));
    content.update();
    log(scanError||"Каталог · "+sources.length+" исходников, "+models.length+" GLB");
    library();
    if(page==="model"){
      if(selected)selected=models.find(m=>m.assetId===selected.assetId);
      modelView.show(selected,modelNote);
    }
    if(["animation","sound"].includes(page))media.show(page);
  }
  window.addEventListener("l2-glb-update",e=>{if(!e.detail?.draft&&!studio.active())studio.ready();reload();});
  window.addEventListener("l2-source-change",()=>{
    if(selected?.kind)selected=undefined;
    if(["animation","sound"].includes(page)){sources=[];media.show(page);}
    category("all");
    reload();
  });
  const search=tree.querySelector("input");
  function listBrushes(){
    const list=tree.querySelector(".brushes div");
    list.replaceChildren();
    for(const [ref,ids] of brushes.filter(([n])=>String(n).includes(search.value))){
      const b=textNode("button","Кисть "+ref+" · "+ids.length+" тр.");
      b.onclick=()=>{
        section("bsp-edit");
        bspTools.querySelector('[data-mode="brush"]').click();
        root.dispatchEvent(new CustomEvent("bsp-choose",{detail:ids[0]}));
      };
      list.append(b);
    }
  }
  search.oninput=listBrushes;
  root.addEventListener("bsp-catalog",({detail:{mesh,catalog}})=>{
    brushes=[...mesh.brushes].sort(([a],[b])=>a-b);
    materials=materialsOf(catalog);
    tree.querySelector(".brushes summary").textContent="Кисти BSP · "+brushes.length;
    listBrushes();library();
    log("BSP · "+brushes.length+" кистей, "+materials.length+" материалов");
    if(!studio.active()&&selected?.material!=null&&["texture","material"].includes(page))openAsset(selected,page);
  });
  const note=bspPanel.querySelector(".edit-note");
  new MutationObserver(()=>{if(note.textContent)log(note.textContent);}).observe(note,{childList:true});
  function section(name){
    if(name!=="asset"&&!studio.close())return;
    page=name==="light"?"light":name==="asset"?page:"world";
    view.hidden=name!=="asset";
    if(page==="world")lastWorld=name;
    const result=select(name);
    worldLights.activate(name==="world-light");
    panels();
    for(const b of header.querySelectorAll("[data-page]"))b.setAttribute("aria-selected",root.dataset.workspace===b.dataset.page);
    for(const b of tree.querySelectorAll("[data-branch]"))b.setAttribute("aria-selected",b.dataset.branch===name);
    sync();
    return result;
  }
  nav.querySelectorAll("[data-tab]").forEach(b=>b.onclick=()=>section(b.dataset.tab));
  tree.onclick=async e=>{
    const id=e.target.closest("[data-branch]")?.dataset.branch;
    if(!id)return;
    if(id==="region23"||id==="static-mesh"){
      await section("static-mesh");
      const map=left.querySelector("[data-region]");
      const index=id==="region23"?1:0;
      if(map.options[index]){map.selectedIndex=index;map.onchange();}
    }else section(id);
  };
  function show(id){
    if(root.dataset.workspace===id){chooseBottom("assets");return;}
    if(!studio.close())return;
    selected=undefined;
    if(id==="world")return section(lastWorld);
    if(id==="light")return section("light");
    page=id;section("asset");
    if(id==="material"){
      inspector.replaceChildren(textNode("h3","Свойства ресурса"),textNode("p","Выберите материал или текстуру на нижней панели."));
      view.replaceChildren(textNode("h3","Материалы и текстуры"),
        textNode("p","Откройте пакет в дереве слева и выберите ресурс внизу."));
      const create=textNode("button","+ Материал");
      create.onclick=()=>studio.start();view.append(create);
    }
  }
  async function openAsset(a,id=a?.group,edit=false){
    if(a?.entry){selected=a;return studio.start(a.entry);}
    if(!studio.close())return;
    selected=a;
    if(id==="model"){
      page="model";section("asset");chooseBottom("assets");
      modelView.show(a);
      return;
    }
    if(id==="source"){
      log("Исходник · "+a.name);
      return;
    }
    const same=id===page;
    page=id;
    section("asset");chooseBottom("assets");
    if(id==="animation"||id==="sound"){
      if(same)media.show(id,a);
      return;
    }
    const label=id==="texture"?"Текстура":"Материал";
    inspector.replaceChildren(textNode("h3",label));
    view.replaceChildren();
    if(!a){
      view.append(textNode("h3",label),textNode("p",scanError||"Нет доступных ресурсов этой категории."));
      return;
    }
    inspector.append(textNode("strong",a.name));
    if(a.bytes!=null){
      inspector.append(textNode("p",a.bytes.toLocaleString("ru")+" байт"));
      view.append(textNode("h3",a.name),textNode("p","Исходный файл · только каталог. Редактирование и воспроизведение пока недоступны."));
      return;
    }
    function editableTexture(item){
      const copy=textNode("button",item.program?.tint?"Копия слоя с цветом":"Создать из текстуры");
      copy.title="Скопировать доступный слой в новый материал";
      copy.onclick=()=>studio.copySource(item);
      inspector.append(copy);
    }
    if(a.clip){studio.guard(showSequence(view,inspector,a.clip,registryNodes,studio));return;}
    if(a.imageAsset){
      const texture=registryNodes.get(a.imageAsset);
      if(texture?.surface?.format==="G16")inspector.append(textNode("p","Карта данных · 16 бит. Яркость показывает старший байт отсчёта."));
      else{
        editableTexture({asset:a.imageAsset,name:a.name});
        const existing=studio.sequences().filter(c=>c.frames.includes(a.imageAsset));
        const create=textNode("button","Новая анимация");
        create.onclick=()=>studio.guard(showSequence(view,inspector,{id:null,name:texture.path.split(".").at(-1)+"_anim",
          frames:[a.imageAsset],fps:10,loop:true,loopStart:0},registryNodes,studio));
        inspector.append(create);
        for(const clip of existing){
          const open=textNode("button","▶ "+clip.name+" · "+clip.frames.length);
          open.onclick=()=>openAsset({clip,name:clip.name,group:"texture"});
          inspector.append(open);
        }
      }
      showGraph(view,inspector,texture,registryNodes,sources[0]?.catalogId);
      return;
    }
    function editableGraph(node,nodes,source){
      const b=textNode("button","Редактировать копию графа");
      b.dataset.matImport="";
      b.onclick=async()=>{b.disabled=true;
        try{await studio.importSource(node,nodes,source);}
        catch(e){inspector.append(textNode("p",e.message));}
        finally{b.disabled=false;}
      };
      inspector.append(b);
    }
    if(a.node){
      if(a.node.kind==="material"){
        const original=()=>openAsset(a,id);
        const open=async()=>{
          const busy=textNode("p","Открываю материал из Content…");
          view.replaceChildren(busy);
          try{
            await studio.importSource(a.node,registryNodes,null,{original,current:()=>busy.isConnected&&page===id&&selected===a});
          }catch(e){
            if(!busy.isConnected||selected!==a||page!==id)return;
            inspector.append(textNode("p",e.message));
            showGraph(view,inspector,a.node,registryNodes,sources[0]?.catalogId);
          }
        };
        const editButton=textNode("button","Редактировать в Content");
        editButton.dataset.matEdit="";
        editButton.onclick=open;
        inspector.append(editButton);
        editableGraph(a.node,registryNodes);
        if(edit)return open();
      }
      const diffuse=registryNodes.get(a.node.links.find(l=>l.property==="Diffuse"||l.property==="Material")?.targetId);
      if(diffuse?.kind==="texture"&&diffuse.surface)editableTexture({asset:diffuse.id,name:diffuse.path,source:a.node.path});
      inspector.append(textNode("p","Static Mesh · "+a.node.classPath));
      showGraph(view,inspector,a.node,registryNodes,sources[0]?.catalogId);
      return;
    }
    inspector.append(textNode("p","Ссылка "+a.material+" · граней "+a.uses));
    if(a.program){
      const labels={wavePreview:"Вода · анимация UV, без ветки отражения",staticPanPreview:"Облака · неподвижны, нет PanDirection",tintAlpha:"Цвет и прозрачность по текстуре",panAlpha:"Движение UV и прозрачность по текстуре"};
      inspector.append(textNode("p",labels[a.program.kind]));
    }
    if(a.size)editableTexture(a);
    if(a.size)inspector.append(textNode("p",a.size.join(" × ")+" пикс."));
    if(id==="material"){
      try{
        const response=await fetch("/bsp-local/graphs",{cache:"no-store"});
        if(response.ok){
          const data=await response.json();
          if(selected!==a||page!==id)return;
          const nodes=new Map(data.nodes.map(n=>[n.id,n]));
          const node=nodes.get(data.roots[a.material]);
          if(node?.ir){
            editableGraph(node,nodes,a);
            showGraph(view,inspector,node,nodes,sources[0]?.catalogId);
            if(a.size){
              const texture=textNode("button","Текстура BSP");
              texture.onclick=()=>openAsset({...a,group:"texture"});
              inspector.append(texture);
            }
            return;
          }
        }
      }catch{log("Граф BSP недоступен");}
      if(selected!==a||page!==id)return;
      const graph=document.createElement("div");
      graph.className="material-flow";
      const source=textNode("button",a.size?"Текстура":"Цвет предпросмотра");
      if(a.size){
        source.prepend(thumb(a));
        source.onclick=()=>openAsset({...a,group:"texture"});
      }else source.disabled=true;
      graph.append(source,textNode("span","→"),textNode("strong",a.name),textNode("span","→"),textNode("b","BSP"));
      view.append(graph,textNode("small","Связи текущего предпросмотра BSP · только чтение"));
    }else{
      const image=thumb(a);
      image.loading="eager";
      const canvas=document.createElement("canvas");
      const controls=document.createElement("div");
      view.append(canvas,controls);
      image.onload=()=>{
        canvas.width=image.naturalWidth;canvas.height=image.naturalHeight;
        const ctx=canvas.getContext("2d",{willReadFrequently:true});
        function channel(i){
          ctx.clearRect(0,0,canvas.width,canvas.height);
          ctx.drawImage(image,0,0);
          if(i>=0){
            const data=ctx.getImageData(0,0,canvas.width,canvas.height);
            for(let j=0;j<data.data.length;j+=4){
              const v=data.data[j+i];
              data.data.set([v,v,v,255],j);
            }
            ctx.putImageData(data,0,0);
          }
          [...controls.children].forEach((b,k)=>b.setAttribute("aria-pressed",i===k-1));
        }
        ["RGBA","R","G","B","A"].forEach((key,k)=>{
          const b=textNode("button",key);
          b.onclick=()=>channel(k-1);
          controls.append(b);
        });
        channel(-1);
      };
      image.onerror=()=>view.replaceChildren(textNode("p","Текстура недоступна"));
      inspector.append(textNode("small","Каналы декодированного PNG для предпросмотра"));
    }
  }
  for(const b of header.querySelectorAll("[data-page]"))b.onclick=()=>show(b.dataset.page);
  window.addEventListener("keydown",e=>{
    if(e.altKey&&!e.repeat&&/^Digit[1-6]$/.test(e.code)&&!root.classList.contains("game")){
      e.preventDefault();show(pages[Number(e.code.at(-1))-1][0]);
    }
  });
  section("bsp-edit");
  studio.ready();
  reload();
}
