import {loadPreview} from "./static-glb.mjs";
import {materialSummary} from "./asset-compiler.mjs";

function el(tag,text,cls){
  const node=document.createElement(tag);
  node.textContent=text;
  if(cls)node.className=cls;
  return node;
}

// A model can exist in Content without ever having been placed in a map.
export function modelSlots(model,registry){
  const slots=new Map();
  for(const link of registry.get(model.assetId)?.links??[]){
    if(Number.isInteger(link.slot))slots.set(link.slot,{id:link.targetId});
  }
  for(const surface of model.game?.surfaces??[]){
    slots.set(surface.slot,{id:surface.id??slots.get(surface.slot)?.id,animation:surface.animation});
  }
  for(const [slot,binding] of Object.entries(model.overrides??{})){
    slots.set(+slot,{id:binding.id??binding.sourceId,animation:binding.animation});
  }
  return [...slots].sort(([a],[b])=>a-b);
}

export function modelStudio({view,inspector,registry,open}){
  let job,waiting=false,status,focus;
  const queue=()=>globalThis.l2EditorCommands;
  function cancel(){
    job?.abort();
    job=null;
    waiting=false;
    // Only remove a packet that the renderer has not consumed yet.
    const index=queue().indexOf("model:show");
    if(index>=0){
      queue().splice(index,1);
      globalThis.l2StaticPreview=null;
    }
  }
  function close(){
    cancel();
    queue().push("model:exit");
  }
  window.addEventListener("l2-editor",({detail:{channel,value}})=>{
    if(channel!=="static-preview"||!waiting||queue().includes("model:show"))return;
    waiting=false;
    if(value!=="ok"){
      status.textContent=value;
      return;
    }
    focus.disabled=false;
    view.hidden=true;
  });
  async function show(model,note){
    cancel();
    queue().push("model:enter");
    const title=model?.path.split(".").at(-1)??"Static Mesh";
    status=el("p",model?"Загрузка модели…":note||"Выберите пакет слева и модель в нижней панели.");
    view.replaceChildren(el("h3",title),status);
    view.hidden=false;
    inspector.replaceChildren(el("h3",model?"Свойства модели":"Static Mesh"));
    if(!model){
      inspector.append(el("p","Здесь появятся геометрия и материалы выбранной модели."));
      return;
    }
    window.dispatchEvent(new CustomEvent("material-mesh",{detail:model.assetId}));
    const nodes=registry();
    const props=el("div","","model-properties");
    focus=el("button","Показать целиком");
    focus.dataset.modelFocus="";
    focus.disabled=true;
    focus.onclick=()=>{queue().push("model:focus");document.getElementById("scene-canvas").focus();};
    props.append(el("strong",title),el("small",model.path),focus);
    function prop(key,value){
      const line=el("div","","model-row");
      line.append(el("span",key),el("strong",value));
      props.append(line);
    }
    prop("Вершины",model.vertices.toLocaleString("ru"));
    prop("Треугольники",model.triangles.toLocaleString("ru"));
    prop("Билборд",(model.game??model).billboard?"Да":"Нет");
    const size=el("small","");
    props.append(size,el("h3","Материалы"),el("small",materialSummary(model)));
    for(const [slot,{id,animation}] of modelSlots(model,nodes)){
      const node=nodes.get(id);
      const b=el("button","№ "+slot+"　"+(node?.path.split(".").at(-1)??(id?"Назначенный материал":"Без материала")));
      b.title=node?.path??b.textContent;
      b.disabled=!id;
      b.onclick=()=>open(id);
      props.append(b);
      if(animation)props.append(el("small",animation.count+" кадров · "+animation.fps+" кадр/с · "+
        (animation.loopStart>=0?"повтор с "+(animation.loopStart+1):"один раз")));
    }
    inspector.append(props);
    const {signal}=job=new AbortController();
    try{
      const result=await loadPreview(model,[0,0,0],url=>fetch(url,{signal}));
      if(signal.aborted)return;
      if(globalThis.l2StaticPreview)throw Error("Предыдущая модель ещё загружается. Повторите выбор.");
      size.textContent="Размеры XYZ · "+result.dimensions.map(v=>v.toLocaleString("ru",{maximumFractionDigits:3})).join(" × ")+" м";
      globalThis.l2StaticPreview=result.bytes;
      waiting=true;
      queue().push("model:show");
    }catch(error){
      if(!signal.aborted)status.textContent=error.message;
    }
  }
  return {show,close};
}
