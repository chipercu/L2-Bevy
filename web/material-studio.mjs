import {columnStep,importGraph} from "./material-import.mjs";
import {types,fresh,make,lower,connect,limit,stages} from "./material-model.mjs";
import {projection} from "./material-preview.mjs";
const endpoint="/asset-compiler/materials";
const dragType="application/x-l2-texture";
const el=(tag,text,cls)=>{
  const e=document.createElement(tag);
  if(text!=null)e.textContent=text;
  if(cls)e.className=cls;
  return e;
};
function button(text,fn,title){
  const b=el("button",text);
  b.type="button";b.onclick=fn;b.title=title||text;
  return b;
}
function options(rows,value){
  const s=el("select");
  for(const [v,label] of rows)s.add(new Option(label,v));
  if(value!=null)s.value=value;
  return s;
}
async function api(path="",data,signal){
  const init={cache:"no-store",signal};
  if(data){
    const status=await fetch("/asset-compiler/status",init);
    if(!status.ok)throw Error("Нужен локальный редактор");
    const binary=data instanceof Uint8Array;
    init.method="POST";
    init.headers={"X-L2-Token":(await status.json()).token,"Content-Type":binary?"application/octet-stream":"application/json"};
    init.body=binary?data:JSON.stringify(data);
  }
  const res=await fetch(endpoint+path,init);
  if(!res.ok)throw Error((await res.json().catch(()=>null))?.error||"Библиотека недоступна");
  if(path==="/preview"){
    const bytes=new Uint8Array(await res.arrayBuffer());
    if(!bytes.length||bytes.length%65536||bytes.length>33554432)throw Error("Повреждён образец");
    return bytes;
  }
  return res.json();
}

// Old graphs use compact rows. Make room for inline controls without
// writing adjusted coordinates to the project just by opening it.
export function cardLayout(boxes){
  const placed=new Map();
  for(const box of [...boxes].sort((a,b)=>a.y-b.y||a.x-b.x||a.id-b.id)){
    const r={...box};
    for(const other of [...placed.values()].sort((a,b)=>a.y-b.y)){
      if(r.x<other.x+other.w&&other.x<r.x+r.w&&r.y<other.y+other.h+16&&other.y<r.y+r.h)
        r.y=other.y+other.h+16;
    }
    placed.set(r.id,r);
  }
  return placed;
}

export function materialStudio({root,view,inspector,activate,refresh,category,models,registry,catalog}){
  let editing;
  let state={materials:[],bindings:{},targets:{}},doc,id,nodeId,undo=[],redo=[],baseline;
  let size,board,layer,status,title,save,undoBtn,redoBtn,popup,preview,renderId=0,request,timer;
  let usage,usageRefresh,active=false,pending=false,meshId,face,scale=1,pan=[0,0],gesture,session=0;
  const current=()=>doc?.nodes.find(n=>n.id===nodeId);
  const dirty=()=>doc&&JSON.stringify(doc)!==baseline;
  const notify=(text,error=false)=>{
    if(status){status.textContent=text;status.title=text;status.classList.toggle("error",error);}
  };
  const ready=async()=>{
    try{state=await api();refresh();}
    catch(e){notify(e.message,true);}
  };
  root.addEventListener("material-face",e=>{face=e.detail;});
  window.addEventListener("material-mesh",e=>{meshId=e.detail;});
  function confirmLeave(){return !pending&&(!dirty()||confirm("Закрыть материал без сохранения изменений?"));}
  let liveTarget,liveButton,draftSerial=0,draftTimer,example;
  function hideExample(){
    if(!example)return;
    const {back,shown}=example;
    example=null;back.hidden=true;view.hidden=false;
    if(shown)window.l2EditorCommands.push("static-preview:hide");
  }
  async function showExample(asset,slot,back){
    hideExample();
    const item=example={back,shown:false};
    try{
      const model=models().find(m=>m.assetId===asset);
      if(!model?.game)throw Error("Сначала подготовьте модель");
      const {loadPreview,placementCommand}=await import("./static-glb.mjs");
      if(example!==item)return;
      notify("Готовлю образец на модели…");
      const binding=await api("/draft",{graph:doc});
      if(example!==item)return;
      const copy={...model,overrides:{...model.overrides,[slot]:binding}};
      // This is a temporary preview entity, independent of map placements.
      const preview=await loadPreview(copy,[0,65,0],url=>fetch(url));
      if(example!==item)return;
      if(window.l2StaticPreview||!window.l2EditorCommands)throw Error("Дождитесь загрузки сцены");
      window.l2StaticPreview=preview.bytes;
      window.l2EditorCommands.push(placementCommand({}));
      item.shown=true;view.hidden=true;back.hidden=false;
      back.scrollIntoView({block:"nearest"});notify("Образец на модели · "+model.path);
    }catch(e){if(example===item){hideExample();notify(e.message,true);}}
  }
  window.addEventListener("l2-editor",({detail})=>{
    if(example?.shown&&detail.channel==="static-preview"&&detail.value!=="ok"){
      hideExample();notify(detail.value,true);
    }
  });
  let terrainRequest=0;
  async function updateTerrain(slot,ref){
    const request=++terrainRequest;
    const url="/bsp-local/terrain"+(slot?"?"+new URLSearchParams({slot,draft:ref}):"");
    const result=await fetch(url,{cache:"no-store"});
    if(!result.ok)throw Error(await result.text());
    const packet=new Uint8Array(await result.arrayBuffer());
    if(request===terrainRequest)globalThis.l2TerrainPacket=packet;
  }
  window.addEventListener("l2-editor",({detail})=>{
    if(detail.channel==="terrain-material"&&detail.value==="error")notify("Слой не обновлён. Проверьте сборку террейна.",true);
  });
  function restoreScene(){
    hideExample();
    clearTimeout(draftTimer);draftSerial++;
    if(!liveTarget)return;
    const old=liveTarget;liveTarget=null;
    liveButton.textContent="Примерить в сцене";view.hidden=false;
    if(old.startsWith("t:"))updateTerrain().catch(e=>notify(e.message,true));
    else if(old.startsWith("b:"))root.dispatchEvent(new CustomEvent("material-bindings",{detail:state.targets}));
    else window.dispatchEvent(new Event("l2-glb-update"));
  }
  function updateScene(){
    const serial=++draftSerial;
    clearTimeout(draftTimer);
    if(!liveTarget)return;
    draftTimer=setTimeout(async()=>{
      try{
        const binding=await api("/draft",{graph:doc});
        if(serial!==draftSerial)return;
        const target=liveTarget;
        if((binding.uvChannel||binding.secondaryUV!=null||binding.maskUV!=null)&&!target.startsWith("m:"))
          throw Error("BSP и террейн поддерживают только UV0");
        if(target.startsWith("t:"))await updateTerrain(target,binding.ref);
        else if(target.startsWith("b:"))root.dispatchEvent(new CustomEvent("material-bindings",{detail:{...state.targets,[target]:binding}}));
        else window.dispatchEvent(new CustomEvent("l2-glb-update",{detail:{draft:{target,binding}}}));
      }catch(e){if(serial===draftSerial){restoreScene();notify(e.message,true);}}
    },350);
  }
  let guard;
  function close(){
    if(guard&&!guard())return false;
    guard=null;
    if(!active)return true;
    if(!confirmLeave())return false;
    restoreScene();active=false;doc=null;session++;request?.abort();clearTimeout(timer);return true;
  }
  function snapshot(){return JSON.stringify(doc);}
  function remember(before){
    if(before===snapshot())return;
    undo.push(before);if(undo.length>80)undo.shift();
    redo.length=0;
  }
  let invalid=false;
  function sync(){
    undoBtn.disabled=!undo.length;redoBtn.disabled=!redo.length;
    save.textContent=pending?"Запись…":dirty()?"Сохранить •":"Сохранить";
    save.disabled=pending||invalid;
  }
  function change(fn,redraw=true){
    const before=snapshot();
    try{fn();}catch(e){notify(e.message,true);return;}
    remember(before);if(redraw)draw();schedule();
  }
  function history(from,to){
    if(!from.length||pending)return;
    to.push(snapshot());doc=JSON.parse(from.pop());
    title.value=doc.name;size.value=doc.size;
    if(!current())nodeId=doc.nodes.at(-1).id;
    draw();schedule();
  }
  function schedule(){
    if(example)hideExample();
    invalid=false;sync();clearTimeout(timer);request?.abort();clearTimeout(draftTimer);draftSerial++;
    const seq=++renderId;
    let compiled;
    try{
      compiled=lower(doc);
      if(compiled.missingUV)throw Error("Эта комбинация UV пока доступна только для редактирования");
    }catch(e){
      invalid=true;save.disabled=true;
      preview.clear();
      restoreScene();notify(e.message,true);return;
    }
    timer=setTimeout(async()=>{
      request=new AbortController();
      try{
        const rgba=await api("/preview",{graph:doc},request.signal);
        if(active&&seq===renderId){
          if(rgba.length!==65536*((compiled.normal?2:1)*(compiled.animation?.count??1)+(compiled.extra?.length??0)))throw Error("Размер образца изменился");
          preview.update(rgba,compiled.profile,compiled.animation,compiled.layers);updateScene();
          notify(dirty()?"Есть изменения":editing&&!state.materials.some(m=>m.id===id)?"Материал Content":id?"Сохранено":"Новый материал");
        }
      }catch(e){if(seq===renderId&&e.name!=="AbortError")notify(e.message,true);}
    },130);
  }
  function nextId(){return Math.max(...doc.nodes.map(n=>n.id))+1;}
  const stageOf=type=>stages.indexOf(["spin","wave"].includes(type)?"oscillate":type==="fadeLinear"?"fade":type);
  function add(type,at,extra={}){
    if(doc.nodes.length>=limit)return notify("Лимит 48 узлов",true);
    const [x,y]=at??[(board.clientWidth*0.5-pan[0])/scale-80,(board.clientHeight*0.5-pan[1])/scale-45];
    change(()=>{
      const n=make(type,nextId(),x,y);
      while(doc.nodes.some(a=>Math.abs(a.x-n.x)<16&&Math.abs(a.y-n.y)<16)){n.x+=24;n.y+=32;}
      if(stageOf(type)>=0){
        let next=doc.nodes.find(a=>a.type==="output");
        while(next.inputs[0]){
          const parent=doc.nodes.find(a=>a.id===next.inputs[0]);
          if(stageOf(parent.type)<stageOf(type))break;
          if(parent.type===type)throw Error("Узел уже есть на выходе");
          next=parent;
        }
        n.inputs[0]=next.inputs[0];next.inputs[0]=n.id;
        n.x=next.x;n.y=next.y;
        for(const a of doc.nodes)if(a.x>=n.x)a.x+=columnStep;
      }
      Object.assign(n,extra);doc.nodes.push(n);nodeId=n.id;
    });
    if(stageOf(type)>=0)fit();
  }
  function remove(){
    if(!current()||current().type==="output")return;
    change(()=>{
      const replacement=stageOf(current().type)>=0?current().inputs[0]:null;
      doc.nodes=doc.nodes.filter(n=>n.id!==nodeId);
      for(const n of doc.nodes)n.inputs=n.inputs.map(i=>i===nodeId?replacement:i);
      nodeId=doc.nodes.at(-1).id;
    });
  }
  async function ingest(item){
    if(item.animation)return api("/image",{animation:item.animation});
    if(item.asset)return api("/image",{asset:item.asset});
    const blob=item instanceof File?item:await fetch("/assets/bsp-local/"+item.material+".png").then(r=>r.blob());
    const img=await createImageBitmap(blob);
    try{
      const {width:w,height:h}=img;
      if(w>4096||h>4096||w*h>2048*2048)throw Error("Максимум 4096 по стороне и 4 194 304 пикселя");
      const canvas=el("canvas");canvas.width=w;canvas.height=h;
      const ctx=canvas.getContext("2d");ctx.drawImage(img,0,0);
      const bytes=new Uint8Array(8+4*w*h),header=new DataView(bytes.buffer);
      header.setUint32(0,w,true);header.setUint32(4,h,true);bytes.set(ctx.getImageData(0,0,w,h).data,8);
      return await api("/image",bytes);
    }finally{img.close();}
  }
  async function image(item,at,replace){
    const s=session;
    try{
      const sample=await ingest(item);
      if(s!==session)return;
      const fields=sampleNode(sample,item.name);
      if(replace&&doc.nodes.includes(replace))change(()=>{
        const uv=replace.values.slice(0,5);
        delete replace.image;delete replace.frames;
        Object.assign(replace,fields);replace.values.splice(0,5,...uv);
      });
      else add(fields.type,at,fields);
    }catch(e){notify(e.message,true);}
  }
  function fileInput(replace){
    const f=el("input");f.type="file";f.accept="image/png,image/jpeg,image/webp";
    f.onchange=()=>{if(f.files[0])image(f.files[0],null,replace);};
    f.click();
  }
  function drag(b,a){
    const item=a.clip?{name:a.name,animation:a.clip.id}:a.imageAsset?{name:a.name,asset:a.imageAsset}:{name:a.name,material:a.material};
    b.draggable=true;
    b.ondragstart=e=>{e.dataTransfer.setData(dragType,JSON.stringify(item));e.dataTransfer.effectAllowed="copy";};
    b.querySelector("img")?.setAttribute("draggable","false");
    return item;
  }
  function point(e){
    const r=board.getBoundingClientRect();
    return [(e.clientX-r.left-pan[0])/scale,(e.clientY-r.top-pan[1])/scale];
  }
  function transform(){layer.style.transform="translate("+pan[0]+"px,"+pan[1]+"px) scale("+scale+")";}
  let wires,boxes;
  function fit(){
    const rows=[...boxes.values()];
    const left=Math.min(...rows.map(n=>n.x)),top=Math.min(...rows.map(n=>n.y));
    const w=Math.max(...rows.map(n=>n.x+n.w))-left,h=Math.max(...rows.map(n=>n.y+n.h))-top;
    scale=Math.max(0.25,Math.min(1.15,(board.clientWidth-36)/w,(board.clientHeight-32)/h));
    pan=[(board.clientWidth-w*scale)/2-left*scale,(board.clientHeight-h*scale)/2-top*scale];transform();
  }
  function selectNode(id){
    nodeId=id;
    for(const r of boxes.values())r.card.classList.toggle("picked",r.id===id);
  }
  function connections(){
    wires.replaceChildren();
    const pin=(id,port)=>{
      const r=boxes.get(id),p=port<0?r.out:r.ports[port];
      return [r.x+p.x,r.y+p.y];
    };
    function wire([x,y],[u,v]){
      const path=document.createElementNS(wires.namespaceURI,"path"),r=Math.max(36,Math.abs(u-x)/2);
      path.setAttribute("d","M"+x+","+y+" C"+(x+r)+","+y+" "+(u-r)+","+v+" "+u+","+v);
      wires.append(path);
    }
    for(const n of doc.nodes)n.inputs.forEach((src,index)=>{
      if(src!==null)wire(pin(src,-1),pin(n.id,index));
    });
    if(gesture?.out)wire(pin(gesture.out.id,-1),gesture.to);
  }
  function position(r){
    r.card.style.left=r.x+"px";r.card.style.top=r.y+"px";
  }
  function draw(){
    wires=document.createElementNS("http://www.w3.org/2000/svg","svg");
    layer.replaceChildren(wires);
    const cards=doc.nodes.map(n=>{
      const t=types[n.type],card=el("div",null,"mat-node"+(nodeId===n.id?" picked":""));
      card.dataset.node=n.id;card.dataset.type=n.type;
      const head=el("strong",t.label);
      card.append(head);
      if(n.type!=="output"){
        const del=button("×",()=>{selectNode(n.id);remove();},"Удалить узел «"+t.label+"»");
        del.className="mat-delete";del.setAttribute("aria-label",del.title);
        head.append(del);
        const b=button("",null,"Выход RGBA · перетащите к входу");
        b.className="mat-out";b.dataset.out=n.id;
        card.append(b);
      }
      n.inputs.forEach((src,index)=>{
        const b=button(t.ports[index],null,src===null?"Вход · перетащите сюда связь":"Нажмите для отключения");
        b.className="mat-in";b.dataset.port=index;b.dataset.linked=src!==null;
        card.append(b);
      });
      properties(n,card);
      layer.append(card);
      return {id:n.id,x:n.x,y:n.y,card};
    });
    boxes=cardLayout(cards.map(r=>{
      const {card}=r;
      const center=b=>({x:card.clientLeft+b.offsetLeft+(b.dataset.out?b.offsetWidth/2:0),
        y:card.clientTop+b.offsetTop+b.offsetHeight/2});
      const output=card.querySelector(".mat-out");
      return {...r,w:card.offsetWidth,h:card.offsetHeight,out:output&&center(output),
        ports:[...card.querySelectorAll(".mat-in")].map(center)};
    }));
    for(const r of boxes.values())position(r);
    connections();
  }
  function events(){
    const editingField=e=>e.target.closest(".mat-fields,.mat-delete");
    board.onfocusin=e=>{
      const card=e.target.closest(".mat-node");
      if(card)selectNode(Number(card.dataset.node));
    };
    board.oncontextmenu=e=>{if(!editingField(e)){e.preventDefault();menu(point(e));}};
    board.onwheel=e=>{
      e.preventDefault();
      if(e.target===document.activeElement&&editingField(e))return;
      const p=point(e),old=scale;
      scale=Math.min(2,Math.max(0.24,scale*Math.exp(-e.deltaY/800)));
      pan=pan.map((x,i)=>x+p[i]*(old-scale));transform();
    };
    board.onpointerdown=e=>{
      if(e.button>1||pending)return;
      popup.hidden=true;
      if(e.button===0&&editingField(e)){
        selectNode(Number(e.target.closest(".mat-node").dataset.node));
        return;
      }
      e.preventDefault();board.focus();
      const card=e.target.closest(".mat-node"),p=point(e);
      const n=card&&doc.nodes.find(n=>n.id===Number(card.dataset.node));
      if(!n||e.button===1)gesture={pan:[...pan],x:e.clientX,y:e.clientY};
      else{
        selectNode(n.id);
        if(e.target.dataset.port!=null){
          const i=Number(e.target.dataset.port);
          if(n.inputs[i]!==null)change(()=>{n.inputs[i]=null;});
          return;
        }
        const r=boxes.get(n.id);
        gesture=e.target.dataset.out?{out:n,to:p}:{move:n,start:p,x:r.x,y:r.y,before:snapshot()};
      }
      board.setPointerCapture(e.pointerId);
    };
    board.onpointermove=e=>{
      if(!gesture)return;
      const g=gesture,p=point(e);
      if(g.pan){pan=[g.pan[0]+e.clientX-g.x,g.pan[1]+e.clientY-g.y];transform();return;}
      if(g.out)g.to=p;
      if(g.move){
        const r=boxes.get(g.move.id);
        r.x=g.move.x=Math.round(g.x+p[0]-g.start[0]);r.y=g.move.y=Math.round(g.y+p[1]-g.start[1]);
        position(r);
      }
      connections();
    };
    board.onlostpointercapture=()=>{
      if(!gesture)return;
      if(gesture.move)remember(gesture.before);
      gesture=null;connections();sync();
    };
    board.onpointerup=e=>{
      const g=gesture;gesture=null;
      if(!g)return;
      if(g.move)remember(g.before);
      if(g.out){
        const port=document.elementFromPoint(e.clientX,e.clientY)?.closest(".mat-in");
        if(port){
          const id=Number(port.closest(".mat-node").dataset.node);
          selectNode(id);
          change(()=>connect(doc,g.out.id,id,Number(port.dataset.port)));
        }
      }
      connections();sync();
    };
    board.ondragover=e=>{e.preventDefault();e.dataTransfer.dropEffect="copy";};
    board.ondrop=e=>{
      e.preventDefault();
      const raw=e.dataTransfer.getData(dragType);
      try{
        const item=raw?JSON.parse(raw):e.dataTransfer.files[0];
        if(!item||(!item.asset&&!item.animation&&!Number.isInteger(item.material)&&!(item instanceof File)))return;
        const id=Number(e.target.closest(".mat-node")?.dataset.node);
        image(item,point(e),doc.nodes.find(n=>["texture","animated"].includes(n.type)&&n.id===id));
      }catch{notify("Не удалось прочитать текстуру",true);}
    };
  }
  function menu(at){
    popup.replaceChildren();
    for(const [type,t] of Object.entries(types)){
      if(type==="output")continue;
      popup.append(button(t.label,()=>{popup.hidden=true;add(type,at);}));
    }
    popup.hidden=false;
    popup.style.left=(at?Math.max(0,Math.min(board.clientWidth-190,pan[0]+at[0]*scale)):12)+"px";
    popup.style.top=(at?Math.max(46,Math.min(board.clientHeight*0.25-50,pan[1]+at[1]*scale+46)):46)+"px";
  }
  function properties(n,card){
    const detail=el("div",null,"mat-fields");
    if(n.type==="animated"){
      detail.append(el("small",(n.label??"Перетащите анимацию из Content")+" · "+(n.frames?.length??0)+" кадров"));
      const choices=(state.animations??[]).map(c=>[c.id,c.name+" · "+c.frames.length+" · "+(registry().get(c.entry)?.path.split(".")[0]??"Content")]);
      choices.sort((a,b)=>a[1].localeCompare(b[1],"ru",{numeric:true}));
      const choose=options([["",n.frames?"Заменить анимацию…":"Выберите анимацию…"],...choices],"");
      choose.onchange=()=>{const clip=state.animations?.find(c=>c.id===choose.value);if(clip)image({animation:clip.id,name:clip.name},null,n);};
      detail.append(choose);
    }
    if(n.type==="fire")detail.append(el("small",n.ramp?"Палитра из пакета · 256 цветов":"Стандартная палитра"));
    if(n.type==="texture"){
      const name=el("small",n.label?.split(".").at(-1)??"Перетащите текстуру");
      name.title=n.label||name.textContent;
      detail.append(name,button("Выбрать файл…",()=>fileInput(n)));
    }
    for(const [index,[label,d,min,max,choices]] of types[n.type].params.entries()){
      const row=el("label",label);
      let f;
      if(choices||n.type==="channel"){
        f=options((choices??["R","G","B","A"]).map((k,i)=>[i,k]),n.values[index]);
        f.onchange=()=>change(()=>{n.values[index]=Number(f.value);},false);
      }else{
        f=el("input");
        if(typeof d==="string")f.type="color";
        else{
          f.type="number";f.min=min;f.max=max;f.step=n.type==="checker"?"1":"any";
          f.required=true;f.title=label+" · "+min+" … "+max;
        }
        f.value=n.values[index];
        let before,initial;
        f.oninput=()=>{
          if(!f.validity.valid)return;
          if(before===undefined){before=snapshot();initial=n.values[index];}
          n.values[index]=f.type==="color"?f.value:f.valueAsNumber;
          schedule();
        };
        function finish(cancel){
          if(before!==undefined){
            if(cancel||!f.validity.valid){n.values[index]=initial;schedule();}
            else remember(before);
          }
          before=undefined;f.value=n.values[index];sync();
        }
        f.onchange=f.onblur=()=>finish(false);
        f.onkeydown=e=>{
          if(f.type!=="number"||!["Enter","Escape"].includes(e.key))return;
          e.preventDefault();e.stopPropagation();
          finish(e.key==="Escape");board.focus({preventScroll:true});
        };
      }
      f.dataset.param=index;f.setAttribute("aria-label",label);
      row.append(f);detail.append(row);
    }
    if(n.type==="output")detail.append(el("small","Для альфа-канала и маски используется красный канал. Измените его узлом «Канал»."));
    card.append(detail);
  }
  function targets(container){
    const kind=options([["b","Грань BSP · 17_22"],["t","Террейн · слой"],["m","Static Mesh · все экземпляры"]],face?"b":"m");
    kind.dataset.matKind="";
    const rows=el("div",null,"mat-rows"),note=el("small"),actions=el("div",null,"mat-actions");
    const bind=button("Назначить",()=>apply(false)),reset=button("Снять",()=>apply(true));
    bind.dataset.matAssign="";reset.dataset.matUnassign="";
    let target;
    liveButton=button("Примерить в сцене",()=>{
      if(liveTarget){restoreScene();return;}
      if(!target||pending)return;
      liveTarget=target;view.hidden=true;liveButton.textContent="Вернуться к графу";updateScene();
    });
    liveButton.dataset.matLive="";
    function update(key){
      if(liveTarget&&liveTarget!==key)restoreScene();
      liveButton.disabled=!key;
      target=key;
      const mat=state.materials.find(m=>m.id===state.bindings[key]);
      const auto=state.materials.find(m=>m.id===state.targets[key]?.id);
      note.textContent=key?"Сейчас · "+(mat?.graph.name??auto?.graph.name??"Исходный материал"):"Выберите поверхность в сцене";
      bind.disabled=!target;reset.disabled=!mat;
    }
    async function apply(clear){
      if(!target||pending)return;
      if(!clear&&(!id||dirty()||!state.materials.some(m=>m.id===id)))return notify("Сначала сохраните материал",true);
      await write("/assign",{target,id:clear?null:id});
      update(target);
    }
    function choose(){
      rows.replaceChildren();update();
      if(kind.value==="t"){
        const slots=state.terrainSlots??[];
        if(!slots.length){note.textContent="Слои террейна недоступны";return;}
        const regions=[...new Set(slots.map(s=>s.region))];
        const region=options(regions.map(id=>[id,id]),regions[0]),layer=el("select");
        region.dataset.matRegion="";layer.dataset.matLayer="";
        const source=el("small");
        rows.append(el("small","Регион и слой"),region,layer,source);
        layer.onchange=()=>{
          const current=slots.find(s=>s.key===layer.value);
          source.textContent="Исходная текстура · "+current.ref+" · Маска · "+current.mask;
          update(current.key);
        };
        region.onchange=()=>{
          const list=slots.filter(s=>s.region===region.value);
          layer.replaceChildren(...list.map(s=>new Option((s.slot+1)+" · "+s.ref,s.key)));
          layer.onchange();
        };
        region.onchange();return;
      }
      if(kind.value==="b"){
        if(!face?.key||!face.axes||["portal","anti","waterAnti"].includes(face.kind))return;
        rows.append(el("small","Кисть / грань · "+face.key+" · "+(face.name??"BSP")));
        update("b:"+face.key);return;
      }
      const list=models().filter(m=>m.game);
      if(!list.length){note.textContent="Подготовьте модели в разделе импорта";return;}
      const select=options([["","Выберите модель"],...list.map(m=>[m.assetId,m.path])],meshId??"");
      const slots=el("select");
      select.dataset.matModel="";slots.dataset.matSlot="";
      const channels=el("small","");
      rows.append(select,channels,slots);
      slots.onchange=()=>update(slots.value!==""?"m:"+select.value+":"+slots.value:undefined);
      select.onchange=async()=>{
        slots.replaceChildren();channels.textContent="";update();
        const model=list.find(m=>m.assetId===select.value);
        if(!model)return;
        meshId=model.assetId;
        channels.textContent="Каналы модели · "+Array.from({length:model.uvSets??1},(_,i)=>"UV"+i).join(", ");
        try{
          const res=await fetch("./assets/meshes/"+model.game.digest+".l2m");
          if(!res.ok)throw Error();
          const data=new DataView(await res.arrayBuffer());
          if(!rows.contains(select)||model.assetId!==select.value)return;
          const count=data.getUint32(20,true);
          if(count>1024||data.getUint32(0,true)!==0x314d324c||data.getBigUint64(4,true)!==BigInt("0x"+model.assetId))throw Error();
          for(let i=0;i<count;i++){
            if(!data.getUint32(56+i*24,true))continue;
            const dep=data.getBigUint64(64+i*24,true).toString(16).padStart(16,"0");
            slots.add(new Option("Слот "+i+" · "+(registry().get(dep)?.path.split(".").at(-1)??"Без материала"),i));
          }
          slots.onchange();
        }catch{note.textContent="Не удалось прочитать слоты модели";}
      };
      select.onchange();
    }
    kind.onchange=choose;
    usage=el("div",null,"mat-rows");
    usageRefresh=()=>{
      const list=Object.keys(state.bindings).filter(k=>state.bindings[k]===id);
      usage.replaceChildren(el("h3","Используется · "+list.length));
      for(const key of list){
        const [kind,asset,slot]=key.split(":");
        const label=kind==="t"?asset+" · слой "+(Number(slot)+1):kind==="b"?"BSP · "+asset:(models().find(m=>m.assetId===asset)?.path??asset)+" · слот "+slot;
        usage.append(button("Снять · "+label,()=>write("/assign",{target:key,id:null}),"Вернуть исходный материал · "+label));
      }
      update(target);
    };
    actions.append(bind,reset);
    container.append(el("h3","Назначение"),kind,rows,note,liveButton,actions,usage);choose();usageRefresh();
  }
  async function write(path,payload){
    if(pending)return;
    restoreScene();pending=true;sync();request?.abort();clearTimeout(timer);
    const before=state.targets;
    try{
      const saved=snapshot();
      state=await api(path,{revision:state.revision,...payload,...(editing?{source:editing.source}:{})});
      if(path==="/save"){id=state.selected;baseline=saved;}
      if(path==="/revert")baseline=snapshot();
      refresh();usageRefresh();
      const changed=prefix=>Object.keys({...before,...state.targets}).some(key=>key.startsWith(prefix)&&before[key]?.ref!==state.targets[key]?.ref);
      if(changed("t:"))await updateTerrain();
      if(changed("b:"))root.dispatchEvent(new CustomEvent("material-bindings",{detail:state.targets}));
      if(editing||changed("m:"))window.dispatchEvent(new Event("l2-glb-update"));
      notify(path==="/save"?(editing?"Сохранено в Content":"Сохранено на диске"):path==="/assign"&&payload.id?"Материал назначен":"Восстановлен исходный материал");
      return true;
    }catch(e){notify(e.message,true);}
    finally{pending=false;sync();}
  }
  function start(entry,context){
    if(active&&!close())return;
    editing=context;
    activate(editing);
    session++;active=true;gesture=null;
    doc=structuredClone(entry?.graph??fresh());id=entry?.id??null;baseline=id?snapshot():"";
    undo=[];redo=[];nodeId=doc.nodes[0].id;
    inspector.replaceChildren();view.replaceChildren();
    const pane=el("div",null,"mat-pane"),top=el("div",null,"mat-tools");
    title=el("input");title.maxLength=80;title.value=doc.name;title.setAttribute("aria-label","Название материала");
    title.readOnly=!!editing;
    if(editing)title.title="Имя и папка меняются в панели ресурсов";
    let prior;
    title.oninput=()=>{prior??=snapshot();doc.name=title.value;sync();};
    title.onchange=()=>{if(prior)remember(prior);prior=null;sync();};
    save=button("Сохранить",()=>write("/save",{graph:doc,id}),"Сохранить · Ctrl+S");save.dataset.matSave="";
    undoBtn=button("↶",()=>history(undo,redo),"Отменить · Ctrl+Z");
    redoBtn=button("↷",()=>history(redo,undo),"Повторить · Ctrl+Y");
    const addBtn=button("+ Узел",()=>popup.hidden?menu():popup.hidden=true,"Добавить узел · Shift+A");
    addBtn.dataset.matAdd="";
    const copy=button("Копия",()=>{
      if(pending)return;
      if(editing){
        const graph=structuredClone(doc);
        graph.name=graph.name.slice(0,70)+" · копия";
        baseline=snapshot();
        start({graph});
        return;
      }
      id=null;doc.name=title.value=doc.name.slice(0,70)+" · копия";baseline="";sync();usageRefresh();notify("Сохраните под новым именем");
    },"Сохранить под другим именем");
    top.append(title,addBtn,undoBtn,redoBtn,button("Вписать",fit),copy,save);
    board=el("div",null,"mat-board");board.tabIndex=0;
    layer=el("div",null,"mat-layer");board.append(layer);
    status=el("span");popup=el("div",null,"mat-popup");popup.hidden=true;
    const foot=el("div",null,"mat-foot");
    foot.append(status,el("small","Shift+A · узел    /    Колесо · масштаб    /    Протяните связь от выхода ко входу"));
    pane.append(top,board,foot,popup);view.append(pane);
    const side=el("div",null,"mat-side");
    inspector.append(side);
    const shape=options([["sphere","Сфера"],["plane","Плоскость"],["cube","Куб"]]);
    shape.dataset.matShape="";
    const canvas=el("canvas");canvas.title="Перетащите для вращения";
    preview=projection(canvas);shape.onchange=()=>preview.shape(shape.value);
    size=options([256,512,1024].map(n=>[n,n+" × "+n]),doc.size);
    size.onchange=()=>change(()=>{doc.size=Number(size.value);},false);
    const row=el("div",null,"mat-actions");
    row.append(shape,size);
    side.append(canvas,row,button("Текстуры библиотеки",()=>category("texture")));
    if(doc.origin)side.append(el("small","Исходный слой · "+doc.origin));
    for(const note of doc.notes??[])side.append(el("small","⚠ "+note));
    if(editing){
      const {original}=editing;
      const reset=button("Вернуть исходный материал",async()=>{
        if(pending||!confirm("Вернуть исходный граф и снять его явные назначения на моделях, BSP и террейне?"))return;
        if(await write("/revert",{id}))original();
      });
      reset.dataset.matRevert="";
      const back=button("Вернуться к графу · Esc",hideExample);
      back.hidden=true;back.dataset.matBack="";
      const usage=el("div",null,"mat-rows");
      usageRefresh=()=>{
        const targets=[];
        for(const m of registry().values())if(m.kind==="mesh")for(const l of m.links){
          if(l.targetId===id&&!state.bindings["m:"+m.id+":"+l.slot])targets.push({asset:m.id,slot:l.slot,label:m.path+" · слот "+l.slot});
        }
        reset.hidden=!state.materials.some(m=>m.source&&m.id===id);
        usage.replaceChildren(el("small","Изменятся слоты моделей · "+targets.length));
        for(const {asset,slot,label} of targets){
          const show=button("▶ "+label,()=>showExample(asset,slot,back),"Показать текущий граф без сохранения · "+label);
          show.dataset.matExample=asset;
          usage.append(show);
        }
      };
      const linked=usageRefresh;
      targets(side);
      const assigned=usageRefresh;
      usageRefresh=()=>{assigned();linked();};
      side.append(button("Исходный граф",original),reset,back,usage);
      usageRefresh();
    }else targets(side);
    draw();events();fit();schedule();board.focus();
  }
  function keys(e){
    if(!active||root.classList.contains("game")||e.target.closest?.("dialog"))return;
    const mod=e.ctrlKey||e.metaKey;
    if(mod&&e.code==="KeyS"){e.preventDefault();e.stopImmediatePropagation();if(!pending){
      if(e.target.closest?.(".mat-fields"))board.focus({preventScroll:true});
      save.click();
    }return;}
    if(e.target.closest?.("input,select,textarea"))return;
    if(mod&&e.code==="KeyZ")(e.shiftKey?redoBtn:undoBtn).click();
    else if(mod&&e.code==="KeyY")redoBtn.click();
    else if(e.shiftKey&&e.code==="KeyA")menu();
    else if(e.code==="Escape"){if(example)hideExample();else popup.hidden=true;}
    else if(e.code==="Delete"||e.code==="Backspace")remove();
    else return;
    e.preventDefault();e.stopImmediatePropagation();
  }
  window.addEventListener("keydown",keys,true);
  window.addEventListener("beforeunload",e=>{if(active&&dirty()){e.preventDefault();e.returnValue=true;}});
  function sampleNode(sample,label){
    const type=sample.frames?"animated":"texture",values=make(type,0,0,0).values;
    if(sample.frames)values.splice(5,3,sample.fps,+sample.loop,sample.loopStart+1);
    return {type,values,label:label.slice(0,180),...(sample.frames?{frames:sample.frames}:{image:sample.image})};
  }
  async function copySource(a){
    try{
      const name=(a.source||a.name).split(".").at(-1);
      const sample=await ingest(a);
      const graph=fresh((name+" · копия").slice(0,80));
      graph.nodes[0]={...make("texture",1,48,96),...sampleNode(sample,a.name)};
      if(sample.frames)graph.size=256;
      graph.origin=a.source||a.name;
      if(a.program?.tint){
        const [r,g,b,alpha]=a.program.tint;
        const color=make("color",3,48,196);
        color.values=["#"+[r,g,b].map(v=>Math.round(v*255).toString(16).padStart(2,"0")).join(""),alpha];
        const mul=make("multiply",4,310,124,[1,3]);
        const out=graph.nodes[1];
        out.x=578;out.y=124;out.inputs[0]=mul.id;
        graph.nodes.push(color,mul);
      }
      start({graph});
    }catch(e){alert(e.message);}
  }
  async function importSource(node,nodes,source,context){
    const current=session;
    const pin={id:node.id,hash:node.packageHash,ref:node.ref};
    if(context){
      const entry=state.materials.find(m=>m.id===node.id);
      context.source=pin;
      if(entry){
        if(entry.source?.hash!==pin.hash||entry.source?.ref!==pin.ref)
          throw Error("Сохранённая правка относится к другой версии пакета.");
        if(context.current())start(entry,context);
        return;
      }
    }
    const graph=await importGraph(node,nodes,async n=>{
      if(n===source)return ingest(source);
      const clip=state.animations?.find(c=>c.entry===n.id&&c.source?.length);
      if(clip)return ingest({animation:clip.id});
      if(n.surface?.digest)return ingest({asset:n.id});
      if(!catalog()||!n.packageHash)throw Error("Обновите каталог источника");
      const {token}=await (await fetch("/asset-compiler/status",{cache:"no-store"})).json();
      const r=await fetch("/asset-compiler/preview",{method:"POST",
        headers:{"Content-Type":"application/json","X-L2-Token":token,"X-L2-Catalog":catalog()},
        body:JSON.stringify({file:n.file,ref:n.ref,digest:n.packageHash,level:0})});
      if(!r.ok)throw Error("Проверьте версию исходной текстуры "+n.path);
      const data=new Uint8Array(await r.arrayBuffer()),end=data.indexOf(10);
      const info=JSON.parse(new TextDecoder().decode(data.subarray(0,end)));
      const {width,height}=info;
      if(end<1||info.path!==n.path||data.length!==end+1+width*height*4||width>4096||height>4096||width*height>2048*2048)
        throw Error("Не удалось проверить текстуру "+n.path);
      const bytes=new Uint8Array(8+width*height*4),view=new DataView(bytes.buffer);
      view.setUint32(0,width,true);view.setUint32(4,height,true);bytes.set(data.subarray(end+1),8);
      return api("/image",bytes);
    },source,new Map(state.materials.filter(m=>m.source).map(m=>[m.id,m])),{repair:true});
    if(current!==session)return;
    if(context){
      if(!context.current())return;
      graph.name=node.path.split(".").at(-1).slice(0,80);
      start({graph,id:node.id},context);
    }else start({graph});
  }
  return {ready,close,start,drag,image,copySource,importSource,active:()=>active,
    guard:fn=>{guard=fn;},sequences:()=>state.animations??[],
    async saveSequence(clip){
      state=await api("/animation",{clip,id:clip.id,revision:state.revision});
      refresh();
      window.dispatchEvent(new Event("l2-glb-update"));
      return state.animations.find(c=>c.id===state.clipId);
    },
    items:()=>[...state.materials.filter(entry=>!entry.source).map(entry=>({name:entry.graph.name,entry,group:"material"})),
      ...(state.animations??[]).map(clip=>({name:clip.name,clip,group:"texture"}))]};
}
