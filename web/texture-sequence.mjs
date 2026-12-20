import {frameAt} from "./material-model.mjs";
import {pixels} from "./material-graph.mjs";

function el(tag,text,cls){
  const n=document.createElement(tag);
  if(text!=null)n.textContent=text;
  if(cls)n.className=cls;
  return n;
}
function button(text,title,click){
  const b=el("button",text);b.title=title;b.setAttribute("aria-label",title);b.onclick=click;
  return b;
}

export function showSequence(view,inspector,original,registry,studio){
  const clip=structuredClone(original);
  const body=el("section",null,"sequence-editor"),canvas=el("canvas");
  const panel=el("div",null,"sequence-fields"),strip=el("div",null,"sequence-frames");
  const stage=el("div",null,"sequence-stage"),tools=el("div",null,"sequence-tools");
  const label=el("span"),timeline=el("input"),status=el("p");
  let selected=0,playing=clip.frames.length>1,start=performance.now(),dirty=!clip.id;
  const images=new Map(),waiting=new Set(),ctx=canvas.getContext("2d");
  const count=()=>clip.frames.length;
  const play=button("Ⅱ","Воспроизведение или пауза",()=>{
    if(!playing&&selected===count()-1)select(0);
    playing=!playing;
    start=performance.now()-selected*1000/clip.fps;sync();
  });
  const title=el("strong",clip.name);
  view.replaceChildren(body);
  inspector.replaceChildren(el("h3","Анимация текстуры"),panel);
  stage.append(canvas);body.append(title,stage,tools,strip);
  timeline.type="range";timeline.min=0;timeline.step=1;timeline.setAttribute("aria-label","Кадр");
  timeline.oninput=()=>select(+timeline.value);
  tools.append(button("⏮","Первый кадр",()=>select(0)),button("‹","Предыдущий кадр",()=>select(selected-1)),play,
    button("›","Следующий кадр",()=>select(selected+1)),timeline,label);
  function field(name,type,value,apply){
    const row=el("label",name),input=el("input");input.type=type;
    if(type==="checkbox")input.checked=value;else input.value=value;
    input.onchange=()=>{if(!input.reportValidity())return;apply(type==="checkbox"?input.checked:input.value);mark();};
    row.append(input);panel.append(row);return input;
  }
  const name=field("Название","text",clip.name,v=>title.textContent=clip.name=v.trim());
  name.maxLength=70;name.required=true;
  const fps=field("Кадров/с","number",clip.fps,v=>clip.fps=+v);
  fps.min=0.01;fps.max=240;fps.step="any";
  const cycle=field("Повтор","checkbox",clip.loop,v=>clip.loop=v);
  const from=field("Цикл с кадра","number",clip.loopStart+1,v=>clip.loopStart=+v-1);
  from.min=1;from.step=1;
  const details=el("small"),hint=el("small","Перетащите текстуру из Content на кадр для замены или на + для добавления. Перемещайте кадры мышью.");
  const save=button("Сохранить","Сохранить последовательность",async()=>{
    if(![name,fps,from].every(f=>f.reportValidity()))return;
    save.disabled=true;
    try{
      const saved=await studio.saveSequence(clip);
      if(body.isConnected){clip.id=saved.id;dirty=false;status.textContent="Сохранено в Content";sync();}
    }catch(e){status.textContent=e.message;save.disabled=false;}
  });
  const create=button("Создать материал","Создать материал из сохранённых кадров",()=>studio.copySource({animation:clip.id,name:clip.name}));
  const actions=el("div",null,"sequence-tools");
  actions.append(button("←","Переместить влево",()=>move(selected,selected-1)),
    button("→","Переместить вправо",()=>move(selected,selected+1)),
    button("Удалить кадр","Удалить из последовательности",()=>{
      if(count()<=1)return;
      clip.frames.splice(selected,1);changed(Math.min(selected,count()-1));
    }));
  panel.append(details,actions,hint,save,create,status);
  const rate=clip.source?.find(f=>f.min!=null||f.max!=null);
  if(clip.source?.length){
    const notes=el("details");notes.append(el("summary","Параметры оригинала"));
    for(const [i,r] of clip.source.entries())if(r.min!=null||r.max!=null||r.prime!=null)
      notes.append(el("div",(i+1)+" · Min "+(r.min??"—")+" · Max "+(r.max??"—")+" · PrimeCount "+(r.prime??"—")));
    panel.append(notes);
    if(clip.flags?.length)panel.append(el("small",
      (rate?"В пакетах есть особые параметры. ":"Скорость в пакете отсутствует. ")+
      "Просмотр использует фиксированную частоту. PrimeCount сохранён без имитации."));
  }
  function sync(){
    label.textContent=(selected+1)+" / "+count();
    timeline.value=selected;play.textContent=playing?"Ⅱ":"▶";
    from.disabled=!cycle.checked;from.max=count();
    save.disabled=!dirty||count()<2;create.disabled=dirty;
    details.textContent=count()+" кадров · "+(count()/clip.fps).toLocaleString("ru",{maximumFractionDigits:3})+" с";
  }
  function mark(){dirty=true;status.textContent="Есть изменения";start=performance.now()-selected*1000/clip.fps;sync();}
  function draw(i){
    if(!body.isConnected||i<0||i>=count())return;
    strip.children[selected]?.removeAttribute("aria-current");
    selected=i;
    strip.children[i]?.setAttribute("aria-current","true");
    const id=clip.frames[i],image=images.get(id);
    if(image){
      if(canvas.width!==image.width||canvas.height!==image.height){canvas.width=image.width;canvas.height=image.height;}
      ctx.putImageData(image,0,0);
    }else load(id);
    sync();
  }
  async function load(id){
    if(waiting.has(id)||images.has(id))return;
    const node=registry.get(id);
    if(!node?.surface){status.textContent="Не найден кадр в Content";playing=false;return;}
    waiting.add(id);
    try{
      const {image}=await pixels(node);
      if(!body.isConnected)return;
      images.set(id,image);
      if(clip.frames[selected]===id)draw(selected);
    }catch(e){playing=false;status.textContent=e.message;}
    finally{waiting.delete(id);}
  }
  function select(i){playing=false;draw(Math.max(0,Math.min(i,count()-1)));}
  function changed(i){
    clip.loopStart=Math.min(clip.loopStart,count()-1);from.value=clip.loopStart+1;
    playing=false;selected=i;render();mark();
  }
  function move(i,j){
    if(i===j||i<0||j<0||i>=count()||j>=count())return;
    clip.frames.splice(j,0,clip.frames.splice(i,1)[0]);changed(j);
  }
  function drop(e,i){
    e.preventDefault();
    try{
      const pos=e.dataTransfer.getData("application/x-l2-frame");
      if(pos)return move(+pos,Math.min(i,count()-1));
      const {asset}=JSON.parse(e.dataTransfer.getData("application/x-l2-texture"));
      const s=registry.get(asset)?.surface,base=registry.get(clip.frames[0])?.surface;
      if(!s||s.format==="G16"||s.width!==base.width||s.height!==base.height)throw Error("Нужна текстура "+base.width+" × "+base.height);
      if(i>=256||s.width*s.height*Math.max(i+1,count())>16777216)throw Error("Слишком много кадров");
      clip.frames[i]=asset;changed(i);
    }catch(e){status.textContent=e instanceof SyntaxError?"Перетащите текстуру из Content":e.message;}
  }
  function render(){
    strip.replaceChildren();timeline.max=count()-1;
    [...clip.frames,null].forEach((id,i)=>{
      const b=button(id?String(i+1):"+",id?registry.get(id)?.path??id:"Добавить выбранный кадр ещё раз",()=>{
        if(id)select(i);
        else if(count()<256){
          const s=registry.get(clip.frames[selected])?.surface;
          if(!s||s.width*s.height*(count()+1)>16777216){status.textContent="Превышен объём кадров";return;}
          clip.frames.push(clip.frames[selected]);changed(i);strip.scrollLeft=strip.scrollWidth;}
      });
      if(id){
        const thumb=el("canvas");thumb.width=thumb.height=64;
        b.prepend(thumb);b.draggable=true;
        b.ondragstart=e=>{playing=false;e.dataTransfer.setData("application/x-l2-frame",String(i));};
        fetch("/asset-compiler/swatch/"+id).then(r=>r.arrayBuffer()).then(data=>{
          if(b.isConnected&&data.byteLength===16384)thumb.getContext("2d").putImageData(new ImageData(new Uint8ClampedArray(data),64),0,0);
        }).catch(()=>{});
      }
      b.ondragover=e=>e.preventDefault();b.ondrop=e=>drop(e,i);
      strip.append(b);
    });
    draw(selected);
  }
  function tick(now){
    if(!body.isConnected)return;
    if(playing&&!document.hidden&&body.offsetWidth){
      const i=frameAt({fps:clip.fps,count:count(),loopStart:clip.loop?clip.loopStart:-1},(now-start)/1000);
      if(i!==selected)draw(i);
      if(!clip.loop&&i===count()-1){playing=false;sync();}
    }
    requestAnimationFrame(tick);
  }
  render();requestAnimationFrame(tick);
  return ()=>!body.isConnected||!dirty||confirm("Закрыть анимацию без сохранения?");
}
