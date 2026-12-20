// Only the source renderer's time-dependent operations need a time control.
// Follow the selected branch, not unrelated nodes in the package.
export function animated(node,graph){
  const todo=new Set([node]);
  for(const n of todo){
    if(!n||todo.size>256)break;
    if(["Engine.TexPanner","Engine.TexOscillator","Engine.FadeColor"].includes(n.classPath))return true;
    for(const e of n.links??[])if(graph.has(e.targetId))todo.add(graph.get(e.targetId));
  }
  return false;
}

export async function pixels(node){
  const {digest,width,height}=node.surface;
  const response=await fetch("/asset-compiler/texture/"+node.id+"/"+digest,{cache:"no-store"});
  if(!response.ok)throw Error("Не удалось открыть уровни текстуры из Content. Обновите каталог.");
  const data=new Uint8ClampedArray(await response.arrayBuffer());
  if(data.length!==width*height*4)throw Error("Изменился размер текстуры. Обновите каталог.");
  return {image:new ImageData(data,width,height)};
}

function channels(bar,canvas,image){
  const ctx=canvas.getContext("2d");
  for(const [i,label] of ["RGBA","RGB","R","G","B","A"].entries()){
    const b=element("button",label);
    b.setAttribute("aria-pressed",i===0);
    b.onclick=()=>{
      const next=i?new ImageData(image.data.slice(),image.width,image.height):image;
      if(i)for(let p=0;p<next.data.length;p+=4){
        if(i>=2)next.data[p]=next.data[p+1]=next.data[p+2]=image.data[p+i-2];
        next.data[p+3]=255;
      }
      ctx.putImageData(next,0,0);
      for(const item of bar.children)item.setAttribute("aria-pressed",item===b);
    };
    bar.append(b);
  }
}

let queue=Promise.resolve();
function element(tag,text,cls){
  const el=document.createElement(tag);
  if(cls)el.className=cls;
  if(text!=null)el.textContent=text;
  return el;
}
const statuses={linked:"Связи проверены",unresolved:"Отсутствует ссылка",unsupported:"Неподдержанный узел",
  duplicate:"Повтор свойства",limit:"Превышен лимит графа",cycle:"Циклическая ссылка",input:"Не хватает входа"};

async function preview(node,catalogId,time){
  const status=await fetch("/asset-compiler/status",{cache:"no-store"});
  if(!status.ok||!catalogId)throw Error("Обновите каталог источника");
  const {token}=await status.json();
  const res=await fetch("/asset-compiler/preview",{method:"POST",
    headers:{"Content-Type":"application/json","X-L2-Token":token,"X-L2-Catalog":catalogId},
    body:JSON.stringify({file:node.file,ref:node.ref,graph:true,digest:node.packageHash,time})});
  if(!res.ok)throw Error(res.status===422?"Для этого узла нет локального образца. Выберите один из входов.":"Проверьте активный источник и обновите каталог.");
  const data=new Uint8Array(await res.arrayBuffer()),end=data.indexOf(10);
  if(end<1)throw Error("Нет описания образца");
  const info=JSON.parse(new TextDecoder().decode(data.subarray(0,end)));
  if(info.path!==node.path||info.time!==time||info.width!==160||info.height!==160||data.length!==end+1+160*160*4)
    throw Error("Узел изменился");
  return {image:new ImageData(new Uint8ClampedArray(data.buffer,end+1),160,160),steps:info.steps};
}

export function showGraph(view,inspector,root,graph,catalogId){
  const panel=element("div",null,"ir-panel");
  const list=element("div",null,"ir-list");
  const detail=element("div",null,"ir-detail");
  const fields=element("div",null,"ir-fields");
  inspector.append(fields);
  const ids=new Set([root.id,...root.ir.order.slice().reverse()]);
  for(const id of ids){
    if(ids.size>=256)break;
    for(const edge of graph.get(id)?.links??[])if(graph.has(edge.targetId))ids.add(edge.targetId);
  }
  const label=node=>node.classPath.replace(/^Engine\./,"");
  function draw(id){
    const node=graph.get(id);
    if(!node)return;
    for(const b of list.children)b.setAttribute("aria-pressed",String(b.dataset.node===id));
    detail.replaceChildren();
    fields.replaceChildren();
    const title=element("h3",label(node)),path=element("strong",node.path);
    const state=element("small",node.ir?.status==="unsupported"&&node.ir.op!=="unsupported"?
      "Исходный импорт не обработал все ветки":statuses[node.ir?.status]??"Нет данных");
    detail.append(title,path,state);
    const inputs=element("div",null,"ir-inputs");
    detail.append(inputs);
    for(const edge of node.links){
      const target=graph.get(edge.targetId);
      const b=element("button",edge.property+"   →   "+(target?label(target):edge.path||"Не задано"));
      b.disabled=!target;
      if(target){b.title=target.path;b.onclick=()=>draw(target.id);}
      inputs.append(b);
    }
    if(node.ir?.profile?.kind==="wavePreview"){
      const blend=graph.get(node.links.find(l=>l.property==="Diffuse")?.targetId);
      const wave=graph.get(blend?.links.find(l=>l.property==="Material1")?.targetId);
      if(wave){
        const layer=element("button","Открыть движущийся слой воды");
        layer.onclick=()=>draw(wave.id);
        inputs.append(layer);
      }
    }
    const sample=element("div",null,"ir-sample"),canvas=element("canvas");
    canvas.width=canvas.height=160;
    canvas.hidden=true;
    const toolbar=element("div",null,"ir-toolbar");
    const note=element("small","Приближённый образец · без освещения сцены");
    const partial=node.ir?.profile?.kind;
    if(partial==="wavePreview"||partial==="staticPanPreview"){
      note.textContent=partial==="wavePreview"?"Полный образец недоступен без ветки отражения. Выберите слой воды.":
        "Направление TexPanner отсутствует. В сцене используется неподвижный слой.";
      const layer=graph.get(node.ir.profile.image);
      if(layer){
        const source=element("button","Открыть исходную текстуру");
        source.onclick=()=>draw(layer.id);
        toolbar.append(source);
      }
    }else{
      const local=node.kind==="texture"&&node.surface?.digest;
      const timed=!local&&animated(node,graph);
      let request=0;
      const current=()=>detail.contains(canvas)&&panel.isConnected;
      const render=ms=>{
        const seq=++request;
        note.textContent=local?"Открываю текстуру…":"Расчёт образца…";
        async function run(){
          if(seq!==request||!current())return;
          try{
            const {image}=local?await pixels(node):await preview(node,catalogId,ms);
            if(seq!==request||!current())return;
            canvas.width=image.width;canvas.height=image.height;
            canvas.getContext("2d").putImageData(image,0,0);
            canvas.hidden=false;
            const dataMap=node.surface?.format==="G16";
            if(local&&!dataMap)channels(toolbar,canvas,image);
            note.textContent=local?image.width+" × "+image.height+(dataMap?" · G16 · Content":" · RGBA · Content"):
              "Образец из исходного пакета · без освещения сцены";
          }catch(e){if(current()&&seq===request)note.textContent=e.message;}
        }
        if(local)run();
        else queue=queue.then(run,run);
      };
      if(timed){
        const slider=element("input"),time=element("span","0 с");
        slider.type="range";slider.min=0;slider.max=2000;slider.step=50;slider.value=0;
        slider.setAttribute("aria-label","Время анимации");
        slider.oninput=()=>{time.textContent=(slider.value/1000).toLocaleString("ru")+" с";};
        slider.onchange=()=>render(+slider.value);
        toolbar.append(element("span","Время анимации"),slider,time);
      }
      queueMicrotask(()=>render(0));
    }
    sample.append(canvas,toolbar,note);
    detail.append(sample);
    fields.append(element("h3","Свойства узла"),element("strong",node.path),element("p",node.file+" · № "+node.ref));
    for(const tag of node.ir?.tags??[]){
      const row=element("div",null,"ir-tag");
      const v=tag.value===null?tag.kind+" · "+(tag.hex?.length??0)/2+" Б":
        (tag.symbol?tag.symbol+" · ":"")+String(tag.value);
      row.append(element("small",tag.name),element("span",v));
      if(tag.hex)row.title=tag.hex.slice(0,400);
      fields.append(row);
    }
    fields.append(element("small","Только записанные свойства. Отсутствующие значения не подставлены."));
  }
  for(const id of ids){
    const node=graph.get(id);
    if(!node)continue;
    const b=element("button");
    b.dataset.node=id;
    b.title=node.path;
    b.append(element("strong",label(node)),element("small",node.path.split(".").at(-1)));
    if(node.ir?.op==="unsupported")b.append(element("small","Только свойства"));
    b.onclick=()=>draw(id);
    list.append(b);
  }
  panel.append(list,detail);
  view.replaceChildren(panel);
  draw(root.id);
}
