// Pointer events are consumed only by the playtest overlay. No scene edits.
export function playPoint(rect,x,y){
  return [2*(x-rect.left)/rect.width-1,1-2*(y-rect.top)/rect.height];
}

export function mountCharacter(root,toolbar){
  const button=document.createElement("button");
  button.id="character-mode";
  button.title="Поставить персонажа на сцену";
  toolbar.querySelector("#editor-hide").before(button);
  const scene=root.querySelector("#scene");
  const layer=document.createElement("div");
  layer.className="character-mode";
  layer.tabIndex=0;
  layer.innerHTML='<div><strong></strong><span>ЛКМ · идти　 WASD · движение　 Shift · бег　 ПКМ · камера　 Колесо · масштаб</span><button>Выйти · Esc</button></div>';
  scene.append(layer);
  const label=layer.querySelector("strong");
  const keys=new Set();
  const statuses={loading:"Загрузка BSP…",miss:"Выберите пол или землю",blocked:"Здесь мало места",idle:"Ожидание",walk:"Ходьба",run:"Бег",air:"В воздухе"};
  let drag,point,dx,dy,wheel;
  function reset(){
    keys.clear();drag=null;point=null;dx=dy=wheel=0;
  }
  function read(){
    const pressed=k=>Number(keys.has(k));
    const result=new Float32Array([pressed("KeyD")-pressed("KeyA"),pressed("KeyS")-pressed("KeyW"),
      pressed("ShiftLeft")||pressed("ShiftRight"),dx,dy,wheel,point?1:0,...(point||[0,0])]);
    point=null;dx=dy=wheel=0;
    return result;
  }
  function set(active){
    reset();
    root.classList.toggle("playing",active);
    layer.hidden=!active;
    for(const panel of root.querySelectorAll(".inspector,.outliner,.editor-bottom,.editor-tools > :not(#character-mode,#editor-hide)"))panel.inert=active;
    button.setAttribute("aria-pressed",String(active));
    button.textContent=active?"■ Завершить":"▶ Персонаж";
    if(active){
      label.textContent="Щёлкните по земле или полу";
      globalThis.l2CharacterInput=read;
      layer.focus();
    }else{
      delete globalThis.l2CharacterInput;
    }
  }
  function close(){
    if(!layer.hidden){set(false);scene.querySelector("canvas").focus()}
  }
  set(false);
  button.onclick=()=>layer.hidden?set(true):close();
  layer.querySelector("button").onclick=close;
  layer.oncontextmenu=e=>e.preventDefault();
  layer.onpointerdown=e=>{
    if(e.target!==layer||drag)return;
    e.preventDefault();
    layer.focus();
    layer.setPointerCapture(e.pointerId);
    drag={id:e.pointerId,x:e.clientX,y:e.clientY,orbit:e.button===2,touch:e.pointerType==="touch"};
  };
  layer.onpointermove=e=>{
    if(drag?.id!==e.pointerId)return;
    const x=e.clientX-drag.x,y=e.clientY-drag.y;
    if(drag.touch&&Math.hypot(x,y)>5)drag.orbit=true;
    if(!drag.orbit)return;
    dx+=x;dy+=y;drag.x=e.clientX;drag.y=e.clientY;
  };
  layer.onpointerup=e=>{
    if(drag?.id!==e.pointerId)return;
    if(!drag.orbit&&e.button===0&&Math.hypot(e.clientX-drag.x,e.clientY-drag.y)<6)
      point=playPoint(layer.getBoundingClientRect(),e.clientX,e.clientY);
    drag=null;
  };
  layer.onlostpointercapture=()=>{drag=null};
  layer.onwheel=e=>{e.preventDefault();wheel+=Math.sign(e.deltaY)*120};
  window.addEventListener("blur",reset);
  for(const type of ["keydown","keyup"])window.addEventListener(type,e=>{
    if(layer.hidden||type==="keydown"&&(e.ctrlKey||e.metaKey||e.altKey))return;
    if(e.code==="Escape"){e.preventDefault();e.stopImmediatePropagation();close();return}
    if(!/^(Key[WASD]|ShiftLeft|ShiftRight)$/.test(e.code))return;
    e.preventDefault();e.stopImmediatePropagation();
    if(type==="keydown")keys.add(e.code);else keys.delete(e.code);
  },true);
  window.addEventListener("l2-editor",({detail:{channel,value}})=>{
    if(!layer.hidden&&channel==="character"&&statuses[value])label.textContent=statuses[value];
  });
  return close;
}
