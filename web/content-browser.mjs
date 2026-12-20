import {glbProfile} from "./static-glb.mjs";
import {modelUrl} from "./asset-compiler.mjs";

const labels={model:"StaticMesh",material:"Материал",texture:"Texture",animation:"Анимация",sound:"Звук",source:"Пакет"};
const simple=s=>s.split(".").at(-1);
const format=new Intl.Collator("ru",{numeric:true,sensitivity:"base"});
const inside=(dir,base)=>!base||dir===base||dir.startsWith(base+"/");
// The registry can arrive before the named Content tree. Do not expose
// the source package folder as a project type while the tree is loading.
function pendingDir(node){
  const folder=({mesh:"StaticMeshes",texture:"Textures",material:"Materials"})[node.kind]??"Objects";
  const parts=node.path.split(".");
  return [folder,...parts.slice(0,-1)].join("/");
}

export function contentItems(list,registry,layout){
  const files=new Map(layout.rows.map(r=>[r.id,r]));
  const users=new Map();
  for(const a of registry.values())for(const id of a.dependencies??[]){
    if(!users.has(id))users.set(id,[]);
    users.get(id).push(a.id);
  }
  return list.map(a=>{
    const id=a.clip?.id??a.assetId??a.node?.id??a.imageAsset??a.entry?.id;
    const node=registry.get(id),local=files.get(id);
    const source=!!a.catalogId;
    const dir=local?.dir??(source?"Исходники/"+a.name.split("/").slice(0,-1).join("/"):
      a.entry?"Materials":node?pendingDir(node):"Maps/17_22/BSP");
    const name=local?.name??(source?a.name.split("/").at(-1):a.entry?a.name:simple(a.name));
    const type=a.clip?"Animated Texture":node?simple(node.classPath):a.entry?"Граф":labels[a.group];
    return {a,id,node,dir,local,name,type,source,used:users.get(id)??[],deps:a.clip?.frames??node?.dependencies??[],
      text:[dir,name,a.name,node?.file,type,node?.classPath].join(" ").toLowerCase()};
  }).sort((a,b)=>format.compare(a.dir,b.dir)||format.compare(a.name,b.name));
}

export function sectionItems(items,section){
  if(section==="model")return items.filter(r=>!r.source&&r.a.group==="model");
  return section==="material"?items.filter(r=>!r.source&&["material","texture"].includes(r.a.group)):items;
}

export function findContent(items,{group="all",dir="",query="",kind="",ids=null}){
  const tokens=query.toLowerCase().split(/\s+/).filter(Boolean);
  return items.filter(r=>inside(r.dir,dir)&&(!kind||kind===r.type)&&
    (group==="source"?r.source:group==="all"?!r.source:r.a.group===group)&&
    (!ids||ids.has(r.id))&&tokens.every(t=>r.text.includes(t)));
}

function el(tag,text,cls){
  const e=document.createElement(tag);
  if(text!=null)e.textContent=text;
  if(cls)e.className=cls;
  return e;
}
function action(label,run,title=label){
  const b=el("button",label);
  b.type="button";b.title=title;b.onclick=run;
  return b;
}
async function api(body){
  const path="/asset-compiler/";
  const opts={cache:"no-store"};
  if(body){
    const {token}=await (await fetch(path+"status",opts)).json();
    Object.assign(opts,{method:"POST",headers:{"Content-Type":"application/json","X-L2-Token":token},body:JSON.stringify(body)});
  }
  const r=await fetch(path+(body?"content":"content.json"),opts);
  const data=await r.json();
  if(!r.ok)throw Error(data.error||"Обновите каталог ресурсов");
  return data;
}

// Draw an orthographic miniature from the actual offline GLB. Bound the
// number of faces and loads, and skip cards outside the visible scroll area.
async function meshThumb(canvas,a){
  const res=await fetch(modelUrl(a));
  if(!res.ok)return;
  const buffer=await res.arrayBuffer();
  if(!canvas.isConnected)return;
  const {bin}=glbProfile(buffer,a);
  const p=new Float32Array(buffer,bin,3*a.vertices);
  const idx=new Uint16Array(buffer,bin+32*a.vertices,3*a.triangles);
  let x0=Infinity,x1=-Infinity,y0=Infinity,y1=-Infinity;
  const points=[];
  for(let i=0;i<p.length;i+=3){
    const x=(p[i]-p[i+2])*.707,y=(p[i]+p[i+2])*.35-p[i+1]*.866;
    x0=Math.min(x,x0);x1=Math.max(x,x1);y0=Math.min(y,y0);y1=Math.max(y,y1);
    points.push([x,y,(p[i]+p[i+2])*.612+p[i+1]*.5]);
  }
  const k=116/Math.max(x1-x0,y1-y0,1e-6),ctx=canvas.getContext("2d");
  ctx.setTransform(k,0,0,k,64-(x1+x0)*k/2,64-(y1+y0)*k/2);
  const faces=[];
  for(let i=0;i<idx.length;i+=3){
    const v=points[idx[i]],w=points[idx[i+1]],u=points[idx[i+2]];
    if(!v||!w||!u)return;
    const d=v[2]+w[2]+u[2];
    faces.push([v,w,u,d]);
  }
  faces.sort((a,b)=>a[3]-b[3]);
  for(const [v,w,u] of faces){
    const ax=w[0]-v[0],ay=w[1]-v[1],az=w[2]-v[2],bx=u[0]-v[0],by=u[1]-v[1],bz=u[2]-v[2];
    const nx=ay*bz-az*by,ny=az*bx-ax*bz,nz=ax*by-ay*bx;
    const l=Math.abs(nx*.25-ny*.78+nz*.57)/(Math.hypot(nx,ny,nz)||1);
    ctx.fillStyle="hsl(168 30% "+(32+50*l)+"%)";
    ctx.beginPath();ctx.moveTo(v[0],v[1]);ctx.lineTo(w[0],w[1]);ctx.lineTo(u[0],u[1]);ctx.fill();
  }
}
async function paint(canvas,r,registry){
  if(r.a.group==="model")return meshThumb(canvas,r.a);
  const id=r.a.imageAsset??r.deps.find(i=>registry.get(i)?.surface?.digest);
  const res=await fetch("/asset-compiler/swatch/"+id);
  if(!res.ok)throw Error();
  const data=new Uint8ClampedArray(await res.arrayBuffer());
  canvas.getContext("2d").putImageData(new ImageData(data,64,64),0,0);
}
function previews(grid,registry){
  let busy=0;
  const pending=new Map();
  function process(){
    while(busy<3&&pending.size){
      const [canvas,r]=pending.entries().next().value;
      pending.delete(canvas);
      observer.unobserve(canvas);
      if(!canvas.isConnected)continue;
      busy++;
      paint(canvas,r,registry()).catch(()=>{canvas.remove();}).finally(()=>{busy--;process();});
    }
  }
  const observer=new IntersectionObserver(entries=>{
    for(const e of entries){
      if(e.isIntersecting)pending.set(e.target,e.target.record);
      else pending.delete(e.target);
    }
    process();
  },{root:grid});
  return {clear(){pending.clear();observer.disconnect();},add(b,r){
    const mesh=r.a.group==="model";
    if(mesh?r.a.triangles>30000||r.a.bytes>4194304:
        !r.a.imageAsset&&!r.deps.some(id=>registry().get(id)?.surface?.digest))return;
    const canvas=el("canvas");
    canvas.width=canvas.height=mesh?128:64;
    canvas.record=r;
    if(!r.a.imageAsset&&!mesh)canvas.title="Входная текстура материала";
    b.prepend(canvas);
    observer.observe(canvas);
  }};
}

export function mountContent(browser,{categories,items,modelNote,registry,choose,inspect,canInspect,icon,thumb,studio,reload,log,chooseBottom}){
  browser.innerHTML='<div class="asset-groups"><input type="search" placeholder="Найти пакет…" aria-label="Найти пакет"><div></div></div>'+
    '<div class="asset-list"><div><select aria-label="Категория"></select><select aria-label="Класс"></select>'+
    '<input type="search" aria-label="Поиск ресурсов" placeholder="Имя, пакет или класс…"><small></small></div>'+
    '<div class="asset-crumbs"></div><div class="asset-grid"></div></div>';
  const get=q=>browser.querySelector(q),left=get(".asset-groups>div"),packages=get(".asset-groups input");
  const bar=get(".asset-list>div"),grid=get(".asset-grid"),query=bar.querySelector("input"),info=get("small");
  const [group,kind]=bar.querySelectorAll("select"),crumbs=get(".asset-crumbs");
  const preview=previews(grid,registry);
  const groups=get(".asset-groups"),list=get(".asset-list");
  let section="",allRows=[],pick=false;
  const modes=new Map();
  let layout={rows:[]},rows=[],dirs=new Map(),dir="",selected=null,related=null,serial=0;
  const expanded=new Set([""]);
  const create=action("+ Материал",()=>studio.start());
  create.dataset.matNew="";
  const refresh=action("↻",async()=>{
    refresh.disabled=true;
    try{await api({action:"refresh"});await reload();await studio.ready();}
    catch(e){info.textContent=e.message;log(e.message);}
    finally{refresh.disabled=false;}
  },"Обновить каталог");
  refresh.dataset.reload="all";
  const mode=action("☷",()=>{mode.setAttribute("aria-pressed",grid.classList.toggle("as-list"));render();},"Список или плитки");
  const all=action("Везде",()=>{navigate(group.value==="source"?"Исходники":"",true);},"Искать по всему разделу");
  bar.append(all,mode,create,refresh);
  function options(){
    group.replaceChildren();
    for(const [id,,name] of categories){
      if(!section||id==="all"||section==="material"&&["material","texture"].includes(id))group.add(new Option(name,id));
    }
  }
  options();
  function scope(page,side,asset){
    const next=["model","material"].includes(page)?page:"";
    create.hidden=group.hidden=kind.hidden=next==="model";
    list.hidden=page!=="world"&&!next;
    groups.hidden=list.hidden;
    if(!next)pick=false;
    if(next===section)return;
    modes.set(section,{dir,group:group.value,kind:kind.value,query:query.value,search:packages.value});
    section=next;pick=false;
    if(section)side.replaceChildren(groups);else browser.prepend(groups);
    options();
    const state=modes.get(section);
    related=null;selected=null;
    group.value=state?.group??"all";query.value=state?.query??"";
    selectDir(state?.dir??"");packages.value=state?.search??"";
    library();
    const row=asset&&rows.find(r=>r.a===asset||r.a.group===asset.group&&r.a.name===asset.name);
    if(row){
      selected=row;group.value="all";kind.value=query.value="";selectDir(row.dir);
    }else if(state&&[...kind.options].some(o=>o.value===state.kind))kind.value=state.kind;
    tree();render();
  }

  function selectDir(v){
    dir=v;
    packages.value="";
    const path=v.split("/");
    for(let n=1;n<path.length;n++)expanded.add(path.slice(0,n).join("/"));
  }
  function navigate(v,keep=false){
    if(section)chooseBottom("assets");
    pick=false;
    const source=inside(v,"Исходники");
    if(!keep||source!==(group.value==="source"))group.value=source?"source":"all";
    selectDir(v);
    if(!keep){query.value="";kind.value="";}
    related=null;selected=null;grid.scrollTop=0;tree();render();
  }
  function tree(){
    const q=packages.value.trim().toLowerCase().replace(/\.(usx|utx)$/,"");
    const frag=document.createDocumentFragment();
    for(const [path,count] of dirs){
      if(q&&path&&!path.toLowerCase().includes(q))continue;
      const ancestors=path.split("/").slice(0,-1);
      if(!q&&ancestors.some((_,i)=>!expanded.has(ancestors.slice(0,i+1).join("/"))))continue;
      const line=el("div",null,"folder-row");
      line.style.paddingLeft=(q||!path||path==="Исходники"?0:Math.min(5,ancestors.length+1)*12)+"px";
      const label=path?(q?path:path.split("/").at(-1)):"Content";
      const b=action("",()=>{expanded.add(path);navigate(path);},path||label);
      b.dataset.folder=path;
      b.setAttribute("aria-selected",path===dir);
      b.append(el("span",label),el("small",count.n));
      if(path&&count.children){
        const toggle=action(expanded.has(path)?"▾":"▸",()=>{
          if(expanded.has(path))expanded.delete(path);else expanded.add(path);tree();
        },"Раскрыть или свернуть "+label);
        toggle.setAttribute("aria-expanded",expanded.has(path));line.append(toggle);
      }else line.append(el("i"));
      line.append(b);frag.append(line);
    }
    left.replaceChildren(frag);
    if(!q)left.querySelector('[aria-selected="true"]')?.scrollIntoView({block:"nearest"});
  }

  function library(){
    allRows=contentItems(items(),registry(),layout);
    rows=sectionItems(allRows,section);
    const folders=new Map([["",{n:0}]]),types=new Set();
    for(const r of rows){
      if(!r.source)folders.get("").n++;
      const parts=r.dir.split("/");
      for(let i=1;i<=parts.length;i++){
        const p=parts.slice(0,i).join("/");
        const entry=folders.get(p)??{n:0,children:false};
        entry.n++;
        if(i<parts.length)entry.children=true;
        folders.set(p,entry);
      }
      types.add(r.type);
    }
    dirs=new Map([...folders].sort(([a],[b])=>a===b?0:!a?-1:!b?1:
      Number(inside(a,"Исходники"))-Number(inside(b,"Исходники"))||format.compare(a,b)));
    const previous=kind.value;
    kind.replaceChildren(new Option("Все классы",""));
    for(const type of [...types].sort())kind.add(new Option(type,type));
    if(types.has(previous))kind.value=previous;
    if(selected)selected=rows.find(r=>r.id?selected.id===r.id:r.a.name===selected.a.name&&r.a.group===selected.a.group);
    if(!dirs.has(dir)){dir="";group.value="all";}
    tree();render();
  }
  function relation(ids,label){
    related={ids:new Set(ids),label};selected=null;dir="";group.value="all";kind.value=query.value="";
    grid.scrollTop=0;tree();render();
  }
  function move(r){
    const dialog=el("dialog",null,"editor-settings move-asset");
    const input=el("input"),folder=el("input"),problem=el("p"),options=el("datalist");
    input.value=r.name;folder.value=r.dir;input.maxLength=100;
    options.id="working-folders";folder.setAttribute("list",options.id);
    for(const p of new Set(["Materials",...layout.rows.map(r=>r.dir)]))options.append(new Option(p));
    const field=(label,control)=>{const e=el("label",label);e.append(control);return e;};
    const generation=layout.generation;
    const save=action("Применить",async()=>{
      save.disabled=true;
      try{
        layout=await api({action:"move",generation,id:r.id,dir:folder.value,name:input.value});
        selectDir(folder.value);group.value="all";related=null;kind.value=query.value=packages.value="";
        selected=r;library();dialog.close();
        grid.querySelector('[aria-selected=true]')?.scrollIntoView({block:"nearest"});
      }catch(e){problem.textContent=e.message;}
      finally{save.disabled=false;}
    });
    dialog.append(el("h2","Имя и расположение в Content"),el("small",r.a.name),
      field("Имя без расширения",input),field("Папка внутри Content",folder),options,
      el("small","Можно указать новую подпапку через /. Исходный пакет и связи сохранятся."),
      problem,action("Отмена",()=>dialog.close()),save);
    dialog.onclose=()=>dialog.remove();browser.append(dialog);dialog.showModal();input.select();
  }
  function breadcrumbs(){
    crumbs.replaceChildren();
    if(related){
      crumbs.append(action("← Все",()=>navigate("")),el("strong",related.label));
    }else{
      if(group.value!=="source")crumbs.append(action("Content",()=>navigate("")));
      const parts=dir?dir.split("/"):[];
      parts.forEach((p,i)=>{
        if(i||group.value!=="source")crumbs.append(el("span","›"));
        crumbs.append(action(p,()=>navigate(parts.slice(0,i+1).join("/"))));
      });
    }
    const r=selected;
    if(!r)return;
    if(r.source&&canInspect(r.a.name)){
      const btn=action("Состав пакета",()=>inspect(r.a));btn.dataset.inspect="";crumbs.append(btn);
    }
    if(!r.id)return;
    crumbs.append(el("strong",r.name));
    if(r.dir!==dir)crumbs.append(action("К папке",()=>navigate(r.dir),r.dir));
    if(section!=="model"&&r.deps.length)crumbs.append(action("Зависимости · "+r.deps.length,()=>relation(r.deps,"Зависимости · "+r.name)));
    if(section!=="model"&&r.used.length)crumbs.append(action("Где используется · "+r.used.length,()=>relation(r.used,"Используют · "+r.name)));
    if(r.local)crumbs.append(action("Имя и папка",()=>move(r)),action("Проводник",async()=>{
      try{await api({action:"show",id:r.id,generation:layout.generation});}
      catch(e){info.textContent=e.message;log(e.message);}
    },"Показать файл в Проводнике"));
  }
  function render(){
    const hits=findContent(related?allRows:rows,{group:group.value,dir,kind:kind.value,query:query.value,ids:related?.ids});
    const note=section==="model"&&modelNote();
    info.textContent=note?"":hits.length.toLocaleString("ru")+" шт.";
    all.disabled=!dir&&!related;
    breadcrumbs();preview.clear();grid.replaceChildren();
    if(!hits.length)grid.append(el("small",note||"Нет совпадений. Измените фильтр или выберите другую папку."));
    let offset=0;
    function more(){
      const part=document.createDocumentFragment();
      for(const r of hits.slice(offset,offset+64)){
        const a=r.a;
        const b=action("",event=>{
          if(texture&&studio.active()&&(event.shiftKey||pick)){
            studio.image(texture);return;
          }
          if(choose(a,r.source&&group.value==="source"?"source":a.group)===false)return;
          if(!b.isConnected)return;
          selected=r;
          for(const other of grid.querySelectorAll('[aria-selected=true]'))other.setAttribute("aria-selected",false);
          b.setAttribute("aria-selected",true);
          breadcrumbs();

        },[r.dir+"/"+r.name+(r.local?.ext??""),r.type,a.name,r.node?.file].filter(Boolean).join("\n"));
        b.dataset.kind=a.group;
        if(r.id)b.dataset.asset=r.id;
        b.setAttribute("aria-selected",selected===r);
        if(a.entry)b.classList.add("mat-custom");
        if(a.size)b.append(thumb(a));
        else{
          b.innerHTML=icon(categories.find(c=>c[0]===a.group)[1]);
          if(!grid.classList.contains("as-list"))preview.add(b,r);
        }
        const label=r.local?.ext===".texture.json"?"Texture · описание":r.type;
        b.append(el("span",r.name),el("small",label),el("small",r.dir,"card-dir"));
        const texture=a.group==="texture"&&(a.size||a.imageAsset||a.clip)&&
          registry().get(a.imageAsset)?.surface?.format!=="G16"?studio.drag(b,a):null;
        if(r.source&&canInspect(a.name))b.ondblclick=()=>inspect(a);
        part.append(b);
      }
      offset+=64;
      if(offset<hits.length){
        const next=action("Ещё…",()=>{next.remove();more();});
        part.append(next);
      }
      grid.append(part);
    }
    more();
  }
  packages.oninput=tree;
  query.oninput=kind.onchange=()=>{selected=null;grid.scrollTop=0;render();};
  function category(id,forGraph=false){
    pick=forGraph;
    group.value=id;
    if(id==="source")selectDir("Исходники");
    else if(dir.startsWith("Исходники")||["animation","sound"].includes(id))selectDir("");
    related=null;selected=null;kind.value=query.value="";grid.scrollTop=0;tree();render();
  }
  group.onchange=()=>category(group.value);
  async function update(){
    const ticket=++serial;
    try{
      const result=await api();
      if(ticket===serial){layout=result;library();}
    }catch(e){log(e.message);info.textContent=e.message;}
  }
  return {library,category,update,scope};
}
