// Load the original only on explicit request. The canvas never enters the scene renderer.
export function mountLightmaps(panel,selection){
  const box=document.createElement("details");
  box.className="bsp-atlas";
  box.innerHTML=`<summary>Карты света оригинала</summary>
    <p>Сверка с сохранённым BSP. На освещение сцены не влияет.</p>
    <button type="button">Сравнить с оригиналом</button>
    <p role="status"></p>
    <div hidden>
      <select aria-label="Вариант карты освещения"></select>
      <canvas width="512" aria-label="Атлас освещения 17_22"></canvas>
      <p data-coverage></p>
      <select data-chart aria-label="Участок карты освещения"></select>
      <p data-chart-info></p>
    </div>`;
  panel.append(box);
  const q=s=>box.querySelector(s);
  const button=q("button"),body=q("div"),status=q("[role=status]"),canvas=q("canvas");
  const variant=q("select"),picker=q("[data-chart]");
  const ctx=canvas.getContext("2d");
  let report,images,selected;
  function draw(){
    ctx.drawImage(images[+variant.value],0,0);
    const id=selection();
    if(report.linked&&id>=0){
      ctx.lineWidth=1;
      ctx.strokeStyle="#60fff1";
      for(const c of report.charts){
        if(c.sources.some(([i])=>i===id))ctx.strokeRect(...c.rect);
      }
    }
    const chart=report.charts[+picker.value];
    q("[data-chart-info]").textContent="";
    if(!chart)return;
    ctx.strokeStyle="#ffbe47";
    ctx.lineWidth=2;
    ctx.strokeRect(...chart.rect);
    const lamps=chart.sources.map(([i,count])=>report.names[i]+" × "+count);
    q("[data-chart-info]").textContent="Зона "+chart.zone+" · совпало треугольников "+chart.triangles+
      " · масок солнца "+chart.sun+(lamps.length?" · "+lamps.join(", "):"");
  }
  function refresh(){
    if(!report||selected===selection())return;
    selected=selection();
    const filter=report.linked&&selected>=0;
    const options=[];
    report.charts.forEach(({key,zone,sources},index)=>{
      if(!filter||sources.some(([i])=>i===selected)){
        const [brush,face]=key.split("/");
        options.push(new Option("Кисть "+brush+" · грань "+face+" · зона "+zone,index));
      }
    });
    q("[data-coverage]").textContent=filter?report.names[selected]+" · участков с масками "+options.length:
      report.linked?"Выберите лампу, чтобы увидеть её участки.":"Набор ламп отличается от оригинала. Показаны все участки.";
    picker.replaceChildren(...options);
    picker.disabled=!options.length;
    if(!options.length)picker.add(new Option("Нет масок","-1"));
    draw();
  }
  variant.onchange=picker.onchange=draw;
  canvas.onclick=e=>{
    const b=canvas.getBoundingClientRect(),x=(e.clientX-b.left)*canvas.width/b.width;
    const y=(e.clientY-b.top)*canvas.height/b.height;
    const index=report.charts.findIndex(({rect:[l,t,w,h]})=>x>=l&&x<l+w&&y>=t&&y<t+h);
    if(index>=0&&[...picker.options].some(o=>+o.value===index)){
      picker.value=String(index);draw();
    }
  };
  button.onclick=async()=>{
    button.disabled=true;body.hidden=true;
    report=null;
    status.textContent="Проверяю карту и привязки…";
    try{
      const response=await fetch("/bsp-local/lightmaps",{cache:"no-store"});
      const data=await response.json();
      if(!response.ok)throw Error(data.error||"Карта недоступна");
      images=await Promise.all(data.images.map(async bytes=>{
        const image=new Image();
        image.src="data:image/png;base64,"+bytes;
        await image.decode();
        return image;
      }));
      variant.replaceChildren(...images.map((_,i)=>new Option("Вариант "+(i+1)+" из "+images.length,i)));
      canvas.height=data.height;
      const {matched,total,uncertain,withoutChart}=data.comparison;
      status.textContent=data.model+" · "+data.charts.length+" участков. Совпало "+matched+" из "+total+
        " треугольников. Без карты "+withoutChart+", требуют проверки "+uncertain+".";
      report=data;
      selected=undefined;
      body.hidden=false;
      refresh();
      button.textContent="Обновить сравнение";
    }catch(e){status.textContent="Не удалось выполнить сверку. Проверьте источник 17_22 и сборку инструментов. "+e.message}
    finally{button.disabled=false}
  };
  return refresh;
}
