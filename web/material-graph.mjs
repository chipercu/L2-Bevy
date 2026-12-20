// Inspector for the immutable compiler snapshot. Only explicit swatch requests
// read the active source again, with a digest pinned to the selected node.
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
      "Есть неподдержанная ветка":statuses[node.ir?.status]??"Нет данных");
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
    }else for(const ms of [0,250,1000,2000]){
      const b=element("button",ms===0?"Кадр 0":String(ms/1000).replace(".",",")+" с");
      b.dataset.swatch=ms;
      b.onclick=async()=>{
        canvas.hidden=true;
        note.textContent="Расчёт кадра…";
        for(const item of toolbar.children)item.disabled=true;
        try{
          const {image,steps}=await preview(node,catalogId,ms);
          canvas.getContext("2d").putImageData(image,0,0);
          canvas.hidden=false;
          note.textContent="Предпросмотр · "+ms+" мс · операций "+steps;
        }catch(e){note.textContent=e.message;}
        finally{for(const item of toolbar.children)item.disabled=false;}
      };
      toolbar.append(b);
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
