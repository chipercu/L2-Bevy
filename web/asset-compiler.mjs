export const catalogUrl="/asset-compiler/catalog.json";
export const modelUrl=m=>"/asset-compiler/"+m.digest+".glb";

export async function readCatalog(){
  const res=await fetch(catalogUrl,{cache:"no-store"});
  if(!res.ok)throw Error("Каталог недоступен");
  const doc=await res.json();
  if(doc.schema!==1||!Array.isArray(doc.models)||
    doc.models.some(m=>!/^[a-f0-9]{64}$/.test(m.digest)))throw Error("Неверный каталог GLB");
  return doc.models;
}

export function mountCompiler(panel){
  panel.innerHTML=`
    <div class="compiler-row">
      <button data-compile="glb">Экспорт USX → GLB</button>
      <button data-compile="terrain">Собрать чанки рельефа</button>
      <strong role="status">Подключение…</strong>
    </div>
    <div class="compiler-row" data-files hidden>
      <label>Готовые модели <select aria-label="Готовые модели"></select></label>
      <a>Скачать GLB</a>
      <span></span>
    </div>
    <pre></pre>
    <small>Карты 17_22 и 17_23 · GLB сохраняются в data/static-mesh. Для просмотра выберите объект в разделе Static Mesh.</small>`;
  const get=s=>panel.querySelector(s);
  const buttons=panel.querySelectorAll("[data-compile]");
  const disable=busy=>buttons.forEach(b=>b.disabled=busy);
  const status=get("strong");
  let token,timer,previous,digest;
  const select=get("select");
  window.addEventListener("l2-glb-select",e=>{
    digest=e.detail;
    if(Array.from(select.options).some(o=>o.value===digest)){
      select.value=digest;
      select.onchange();
    }
  });
  disable(true);
  async function list(){
    const models=await readCatalog();
    get("[data-files]").hidden=!models.length;
    select.replaceChildren(...models.map(m=>new Option(m.path,m.digest)));
    if(!models.length)return;
    if(models.some(m=>m.digest===digest))select.value=digest;
    select.onchange=()=>{
      const m=models[select.selectedIndex];
      digest=m.digest;
      get("a").href=modelUrl(m);
      get("a").download=m.path+".glb";
      get("span").textContent=m.vertices+" вершин · "+m.triangles+" треугольников";
    };
    select.onchange();
  }
  async function refresh(){
    clearTimeout(timer);
    try{
      const res=await fetch("/asset-compiler/status",{cache:"no-store"});
      if(!res.ok)throw Error("Для экспорта запустите L2 - Run Client в IDEA");
      const t=await res.json();
      token=t.token;
      const busy=t.state==="running";
      status.textContent=({idle:"Готов к работе",running:"Выполняется…",done:"Готово",failed:"Ошибка сборки"})[t.state];
      get("pre").textContent=t.log;
      disable(busy);
      if(busy)timer=setTimeout(refresh,650);
      else{
        if(t.kind==="glb"&&previous==="running")window.dispatchEvent(new Event("l2-glb-update"));
        await list();
      }
      previous=t.state;
    }catch(e){status.textContent=e.message;}
  }
  buttons.forEach(b=>b.onclick=async()=>{
    disable(true);
    try{
      const res=await fetch("/asset-compiler/"+b.dataset.compile,{method:"POST",headers:{"X-L2-Token":token}});
      if(res.ok)previous="running";
      if(!res.ok&&res.status!==409)throw Error("Не удалось запустить сборку · "+res.status);
      await refresh();
    }catch(e){status.textContent=e.message;disable(false);}
  });
  return refresh;
}
