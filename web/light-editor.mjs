import {mountLightmaps} from "./lightmaps.mjs";
import {mountLampGizmo} from "./light-gizmo.mjs";
import {readLights,compileLights,range,lumens,tint} from "./light-model.mjs";

const title=(l,id)=>"№"+(id+1)+" · "+(l.type===6?"Фоновый":l.type!==1||!l.brightness||!l.radius?"Выключен":"Точечный");
const number=(key,label,min,max,step)=>`<label>${label}
  <input type="number" data-field="${key}" min="${min}" max="${max}" step="${step}"></label>`;
const ui=`<h3>Освещение</h3>
  <select data-source aria-label="Источники света"></select>
  <p data-info>Нажмите на значок лампы или выберите источник из списка. Серые выключены, сиреневые обозначают фоновый свет.</p>
  <div data-properties hidden>
    <div class="buttons"><button data-tool="focus">В кадр · F</button><button data-tool="reset">Сбросить</button></div>
    <h4>Положение · м</h4>
    ${["x","y","z"].map(k=>number(k,k.toUpperCase(),-99999,99999,0.01)).join("")}
    <h4><i data-tint></i> Свет</h4>
    <label>Режим<select data-field="type"><option value="1">Точечный</option>
      <option value="0">Выключен</option><option value="6" disabled>Фоновый</option></select></label>
    ${number("radius","Радиус, м",1,24,0.1)}
    ${number("brightness","Поток, лм",0,90000,100)}
    <label>Тон<input type="range" data-field="hue" min="0" max="255"></label>
    <label>Насыщенность<input type="range" data-field="saturation" min="0" max="255"></label>
    <div class="buttons"><button data-tool="move">Позиция · G</button><button data-tool="scale">Радиус · R</button></div>
    <p data-tip></p>
  </div>
  <button data-tool="save">Сохранить свет · Ctrl+S</button>
  <p data-status role="status"></p>`;

export function mountLights(root,right,sync){
  const panel=document.createElement("section");
  panel.hidden=true;
  panel.dataset.panel="world-light";
  panel.innerHTML=ui;
  right.append(panel);
  const get=s=>panel.querySelector(s);
  const list=get("[data-source]"),status=get("[data-status]");
  let active=false,id=-1,op="move",base,original=[],lights=[],changes={},saved="{}",revision;
  let loading=false,saving=false,before;
  const undo=[],redo=[];
  const dirty=()=>JSON.stringify(changes)!==saved;
  const enabled=key=>({save:dirty()&&!saving,undo:!!undo.length,redo:!!redo.length,
    reset:!!changes[id],focus:id>=0,move:id>=0,scale:id>=0})[key]??false;
  const atlas=mountLightmaps(panel,()=>id);
  const gizmo=mountLampGizmo(root,{state:()=>({active,id,lights,op}),select,change,finish});

  function refresh(){
    const l=lights[id];
    atlas();
    list.value=String(id);
    get("[data-properties]").hidden=!l;
    if(l){
      get("[data-info]").textContent="Исходная зона "+l.zone+(l.corona?" · корона":"")+
        (l.type===6?" · фоновый свет не излучает как точечный":"");
      get("[data-tint]").style.background=tint(l);
      const fields={...l,radius:range(l),brightness:lumens(l),saturation:255-l.saturation};
      for(const input of panel.querySelectorAll("[data-field]")){
        input.value=+fields[input.dataset.field].toFixed(3);
      }
      get("[data-tip]").textContent=op==="move"?"Тяните стрелки X, Y, Z. Высота по Y. Shift для точной настройки.":"Тяните жёлтый ромб. Пунктир показывает границу освещения.";
      list.options[id+1].textContent=title(l,id)+(changes[id]?" *":"");
    }
    for(const b of panel.querySelectorAll("[data-tool]")){
      b.disabled=!enabled(b.dataset.tool);
      if(["move","scale"].includes(b.dataset.tool))b.setAttribute("aria-pressed",b.dataset.tool===op);
    }
    gizmo.draw();
    if(active)sync();
  }
  function select(index){
    gizmo.end();finish();
    id=index;
    refresh();
  }
  function apply(next){
    const data=compileLights(base,next);
    changes=next;
    lights=readLights(data);
    // The WASM bridge consumes only the most recent drag sample.
    globalThis.l2LampPreview=data;
    status.textContent=dirty()?"Есть несохранённые правки":"";
    refresh();
  }
  function change(key,value){
    if(!Number.isFinite(value)||Math.abs(value)>=100000)return;
    before??={id,changes};
    const next={...changes,[id]:{...changes[id],[key]:value}};
    if(value===original[id][key])delete next[id][key];
    if(!Object.keys(next[id]).length)delete next[id];
    apply(next);
  }
  function finish(cancel=false){
    if(!before)return;
    const prev=before;
    before=undefined;
    if(cancel)return apply(prev.changes);
    if(JSON.stringify(changes)!==JSON.stringify(prev.changes)){
      undo.push(prev);
      if(undo.length>100)undo.shift();
      redo.length=0;
      if(active)sync();
    }
  }
  function history(from,to){
    if(!from.length)return;
    const prev=from.pop();
    to.push({id:prev.id,changes});
    id=prev.id;
    apply(prev.changes);
  }
  async function request(body){
    const response=await fetch("/bsp-local/lights",body?{method:"POST",
      headers:{"Content-Type":"application/json"},body:JSON.stringify(body)}:{cache:"no-store"});
    const result=await response.json();
    if(!response.ok)throw Error(result.error||"Не удалось загрузить освещение");
    return result;
  }
  async function save(){
    if(!enabled("save"))return;
    const snapshot=JSON.stringify(changes);
    saving=true;
    refresh();
    try{
      revision=(await request({revision,changes})).revision;
      saved=snapshot;
      status.textContent=dirty()?"Есть новые правки":"Сохранено в Content";
    }catch(e){status.textContent=e.message}
    finally{saving=false;refresh()}
  }
  function action(key){
    gizmo.end();finish();
    if(!enabled(key))return;
    switch(key){
      case "undo":return history(undo,redo);
      case "redo":return history(redo,undo);
      case "save":return save();
      case "reset":{
        before={id,changes};
        const next={...changes};
        delete next[id];
        apply(next);finish();return;
      }
      case "focus":{
        const {x,y,z}=lights[id];
        globalThis.l2EditorCommands.push("bsp-focus:"+[x,y,z,2.5].join(","));
        break;
      }
      default:op=key;refresh();
    }
    root.querySelector("#scene-canvas").focus();
  }
  list.onchange=()=>{
    select(+list.value);
    root.querySelector("#scene-canvas").focus();
  };
  panel.onclick=e=>{
    const key=e.target.closest("[data-tool]")?.dataset.tool;
    if(key)action(key);
  };
  panel.oninput=e=>{
    const input=e.target;
    if(input.type!=="range")return;
    const key=input.dataset.field,value=+input.value;
    change(key,key==="saturation"?255-value:value);
  };
  panel.onchange=e=>{
    const input=e.target,key=input.dataset.field;
    if(!key)return;
    if(input.type==="range")return finish();
    const n=Number(input.value);
    if(input.value===""||!Number.isFinite(n)||n<Number(input.min||0)||n>Number(input.max||1)){
      refresh();status.textContent="Значение вне диапазона";return;
    }
    change(key,key==="radius"?n*4:key==="brightness"?n/180:n);
    finish();
  };
  window.addEventListener("keydown",e=>{
    if(!active||root.classList.contains("playing")||root.classList.contains("game")||e.altKey)return;
    if(e.key==="Escape"){gizmo.end(true);return}
    const mod=e.ctrlKey||e.metaKey;
    if(!(mod&&e.code==="KeyS")&&e.target.closest?.("input,select,textarea,[contenteditable]"))return;
    const key=mod?({KeyZ:e.shiftKey?"redo":"undo",KeyY:"redo",KeyS:"save"})[e.code]:
      ({KeyF:"focus",KeyG:"move",KeyR:"scale"})[e.code];
    if(!key||document.pointerLockElement&&!mod)return;
    e.preventDefault();
    e.stopImmediatePropagation();
    if(e.repeat)return;
    if(mod&&e.code==="KeyS")document.activeElement.blur();
    action(key);
  },true);
  window.addEventListener("beforeunload",e=>{
    if(dirty()){e.preventDefault();e.returnValue=true}
  });
  window.addEventListener("l2-editor",({detail})=>{
    if(detail.channel==="lamp-preview"&&detail.value!=="ok")status.textContent="Ошибка предпросмотра света";
  });
  async function activate(on){
    active=on;
    if(!active){gizmo.end();finish();gizmo.draw();return}
    if(base||loading)return refresh();
    loading=true;
    status.textContent="Загрузка источников…";
    try{
      const result=await request();
      base=Uint8Array.from(result.base);
      original=readLights(base);
      revision=result.revision;
      saved=JSON.stringify(result.changes);
      list.replaceChildren(new Option("Выбрать источник · "+original.length,"-1"));
      list.options[0].disabled=true;
      applyInitial(result.changes);
    }catch(e){status.textContent=e.message}
    finally{loading=false;refresh()}
  }
  function applyInitial(patches){
    changes=patches;
    const data=compileLights(base,changes);
    lights=readLights(data);
    globalThis.l2LampPreview=data;
    lights.forEach((l,i)=>list.add(new Option(title(l,i)+(changes[i]?" *":""),i)));
    status.textContent="";
  }
  return {activate,enabled,action,pressed:key=>key===op};
}
