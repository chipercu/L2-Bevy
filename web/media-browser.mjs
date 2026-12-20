// File catalog and per-package tables come from the local editor. Only open
// the selected package. Export metadata does not imply a decoded clip.
const primary={animation:"Engine.MeshAnimation",sound:"Engine.Sound"};
const titles={animation:"Анимации",sound:"Звук"};
const fileName=p=>p.split("/").at(-1);
const ext=p=>p.split(".").at(-1).toUpperCase();
const compare=new Intl.Collator("ru",{numeric:true,sensitivity:"base"});
function el(tag,text,cls){
  const e=document.createElement(tag);
  if(text!=null)e.textContent=text;
  if(cls)e.className=cls;
  return e;
}
function button(text,click){
  const b=el("button",text);
  b.type="button";b.onclick=click;
  return b;
}
export function packageObjects(page,table){
  const objects=table.exports.filter(r=>r.classPath!=="Core.Package");
  const focus=objects.filter(r=>r.classPath===primary[page]);
  return {objects,focus,initial:focus.length?primary[page]:""};
}
export function mediaFolders(files,page,query=""){
  const folders=new Map();
  const q=query.toLowerCase().trim();
  for(const file of files){
    if(file.group!==page||!file.name.toLowerCase().includes(q))continue;
    const parent=file.name.split("/").slice(0,-1).join("/");
    if(!folders.has(parent))folders.set(parent,[]);
    folders.get(parent).push(file);
  }
  for(const list of folders.values())list.sort((a,b)=>compare.compare(a.name,b.name));
  return folders;
}

export async function packageTable(asset,lookup=[],signal){
  const status=await fetch("/asset-compiler/status",{cache:"no-store",signal});
  if(!status.ok)throw Error("Сервис редактора недоступен");
  const {token}=await status.json();
  const res=await fetch("/asset-compiler/tables",{method:"POST",signal,
    headers:{"Content-Type":"application/json","X-L2-Token":token,"X-L2-Catalog":asset.catalogId},
    body:JSON.stringify({file:asset.name,lookup})});
  const table=await res.json();
  if(!res.ok)throw Error(table.error||"Пакет недоступен");
  return {table,token};
}

export function mediaBrowser({side,dock,view,inspector,files,icon,inspect,chooseBottom,reload}){
  const search=el("input"),folders=el("div",null,"media-folders");
  search.type="search";search.placeholder="Пакет или файл…";
  search.setAttribute("aria-label","Найти пакет или файл");
  const bar=el("div",null,"media-bar"),grid=el("div",null,"asset-grid");
  const query=el("input"),kind=el("select"),count=el("small");
  const back=button("Все пакеты",()=>openFolder(""));
  query.type="search";query.placeholder="Поиск…";
  query.setAttribute("aria-label","Найти элемент пакета");
  kind.setAttribute("aria-label","Класс объекта");
  const update=button("Обновить",reload);
  bar.append(back,kind,query,count,update);
  let page,file,folder,table,objects=[],chosen,ticket=0,queue=Promise.resolve();
  const isPackage=a=>/\.(ukx|uax)$/i.test(a.name);
  const folderOf=a=>a.name.split("/").slice(0,-1).join("/");
  const details=(key,value)=>{
    const line=el("div",null,"media-prop");
    line.append(el("small",key),el("span",String(value)));inspector.append(line);
  };
  function heading(title,message){
    const badge=el("div",null,"media-icon");
    badge.innerHTML=icon(page==="animation"?"anim":"sound");
    view.replaceChildren(badge,el("h3",title),el("p",message));
  }
  function properties(obj){
    chosen=obj;
    inspector.replaceChildren(el("h3",obj?obj.name:fileName(file.name)));
    details("Путь",obj?.path??file.name);
    if(obj){
      details("Класс",obj.classPath);
      details("Номер экспорта",obj.ref);
      details("Размер объекта",obj.size.toLocaleString("ru")+" Б");
      details("Смещение в пакете",obj.offset.toLocaleString("ru"));
      details("Пакет",file.name);
    }
    details("Формат",ext(file.name));
    details("Размер файла",file.bytes.toLocaleString("ru")+" Б");
    if(table){
      const parent=obj?.outer>0?table.exports.find(r=>r.ref===obj.outer):null;
      if(parent)details("Владелец",parent.path);
      details("Версия / лицензия",table.version+" / "+table.license);
      details("Объекты / ссылки",table.exports.length+" / "+table.imports.length);
      inspector.append(button("Состав пакета",()=>inspect(file)));
    }
    heading(obj?.name??fileName(file.name),obj?obj.classPath+" · "+fileName(file.name):file.name);
    view.append(el("small","Сведения об объекте · воспроизведение пока не поддерживается"));
    for(const b of grid.querySelectorAll("[data-ref]"))b.setAttribute("aria-selected",+b.dataset.ref===obj?.ref);
    for(const b of folders.querySelectorAll("[data-ref]"))b.setAttribute("aria-selected",+b.dataset.ref===obj?.ref);
  }
  function tree(){
    const branches=mediaFolders(files(),page,search.value);
    folders.replaceChildren();
    if(!branches.size)folders.append(el("small",search.value?"Нет совпадений":"Проверьте источник в настройках редактора."));
    for(const [name,list] of branches){
      const group=el("details"),summary=el("summary",name+" · "+list.length);
      group.open=!!search.value||folder===name||(!folder&&(page==="animation"||name==="Sounds"));
      group.append(summary);
      const show=button("Все файлы папки",()=>openFolder(name));
      show.setAttribute("aria-selected",!file&&folder===name);group.append(show);
      for(const a of list){
        const active=file?.name===a.name;
        const b=button(fileName(a.name),()=>openFile(a));
        b.dataset.package=a.name;b.title=a.name;b.setAttribute("aria-selected",active);
        group.append(b);
        if(active&&table){
          for(const item of objects.filter(o=>o.classPath===primary[page]).slice(0,80)){
            const leaf=button(item.name,()=>{
              chooseBottom("assets");query.value="";kind.value=primary[page];chosen=item;
              render();properties(item);
              grid.querySelector('[aria-selected="true"]')?.scrollIntoView({block:"nearest"});
            });
            leaf.title=item.path;leaf.dataset.ref=item.ref;
            leaf.setAttribute("aria-selected",item.ref===chosen?.ref);group.append(leaf);
          }
          const more=objects.filter(o=>o.classPath===primary[page]).length-80;
          if(more>0)group.append(el("small","Ещё "+more+" внизу, в составе пакета"));
        }
      }
      folders.append(group);
    }
    if(!search.value){
      const active=folders.querySelector('[data-ref][aria-selected="true"]')??folders.querySelector('[data-package][aria-selected="true"]');
      active?.scrollIntoView({block:"center"});
    }
  }
  function render(){
    const q=query.value.trim().toLowerCase();
    const hits=objects.filter(r=>table?(!kind.value||kind.value===r.classPath)&&
      (r.path+" "+r.classPath).toLowerCase().includes(q):r.name.toLowerCase().includes(q));
    count.textContent=hits.length.toLocaleString("ru")+" шт.";
    grid.replaceChildren();grid.scrollTop=0;
    function more(start){
      const part=document.createDocumentFragment();
      for(const r of hits.slice(start,start+80)){
        const b=button("",()=>table?properties(r):openFile(r));
        b.innerHTML=icon(table?page==="animation"?"anim":"sound":isPackage(r)?"archive":"sound");
        b.append(el("span",table?r.name:fileName(r.name)),el("small",table?r.classPath.split(".").at(-1):ext(r.name)));
        b.title=r.path??r.name;
        if(table)b.dataset.ref=r.ref;
        b.setAttribute("aria-selected",table?chosen?.ref===r.ref:file===r);
        part.append(b);
      }
      if(hits.length>start+80){
        const next=button("Ещё…",()=>{next.remove();more(start+80);});
        part.append(next);
      }
      grid.append(part);
    }
    if(!hits.length)grid.append(el("small",q?"Нет совпадений":"Нет доступных элементов"));
    more(0);
  }
  function openFolder(name){
    ticket++;file=table=chosen=null;folder=name;
    back.onclick=()=>openFolder("");
    query.value="";kind.hidden=true;back.disabled=!name;back.textContent="Все файлы";
    objects=[...mediaFolders(files(),page)].flatMap(([dir,items])=>!name||name===dir?items:[]);
    const title=name||titles[page];
    heading(title,objects.length?"Выберите пакет или файл слева либо на нижней панели.":"Выберите источник в настройках редактора.");
    inspector.replaceChildren(el("h3",title));
    details("Файлы",objects.length);
    details("Пакеты",objects.filter(isPackage).length);
    tree();render();chooseBottom("assets");
  }
  function openFile(a){
    chooseBottom("assets");
    const seq=++ticket;
    folder=folderOf(a);file=a;table=chosen=null;query.value="";kind.hidden=true;
    back.disabled=false;back.textContent="← "+folder;
    back.onclick=()=>openFolder(folder);
    if(!isPackage(a)){
      objects=files().filter(r=>r.group===page&&folderOf(r)===folder);
      tree();render();properties();return;
    }
    objects=[];tree();properties();grid.replaceChildren();count.textContent="";
    heading(fileName(a.name),"Читаю таблицы пакета…");
    queue=queue.then(async()=>{
      if(seq!==ticket)return;
      const result=await packageTable(a);
      if(seq!==ticket)return;
      table=result.table;
      const data=packageObjects(page,table);
      objects=data.objects;
      const classes=new Map();
      for(const r of objects)classes.set(r.classPath,(classes.get(r.classPath)??0)+1);
      kind.hidden=false;
      kind.replaceChildren(new Option("Все классы",""));
      for(const [key,n] of classes)kind.add(new Option(key.split(".").at(-1)+" · "+n,key));
      kind.value=data.initial;
      chosen=data.focus[0]??objects[0];
      tree();render();properties(chosen);
    }).catch(e=>{
      if(seq===ticket){
        heading(fileName(a.name),e.message);
        grid.replaceChildren(button("Повторить",()=>openFile(a)));
      }
    });
  }
  query.oninput=render;
  kind.onchange=()=>{
    query.value="";render();
    properties(objects.find(o=>!kind.value||o.classPath===kind.value));
  };
  search.oninput=tree;
  function show(id,initial){
    page=id;search.value="";
    side.replaceChildren(search,folders);
    dock.replaceChildren(bar,grid);
    if(initial)openFile(initial);else openFolder("");
  }
  return {show,stop(){ticket++;page=null;}};
}
