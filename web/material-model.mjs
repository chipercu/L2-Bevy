// The versioned graph is shared between the local editor and its server.
// No expressions or shader source are accepted from material documents.
export function frameAt({count,fps,loopStart},seconds){
  const tick=Math.max(0,Math.floor(seconds*fps));
  return tick<count?tick:loopStart<0?count-1:loopStart+(tick-loopStart)%(count-loopStart);
}
const uv=[["Масштаб U",1,-64,64],["Масштаб V",1,-64,64],["Сдвиг U",0,-64,64],["Сдвиг V",0,-64,64],["Поворот °",0,-360,360]];
export const types={
  color:{label:"Цвет",ports:[],params:[["Цвет","#38cbb0"],["Альфа",1,0,1]]},
  fire:{label:"FireTexture · палитра",ports:[],params:[["Нагрев",0.9,0,1],["Область",0.25,0,1],["Частота",0.2,0,1],["Фаза",0,0,1]]},
  step:{label:"MaterialSequence · по событию",ports:["A","B","C","D"],params:[["Шаг",0,0,3,["A","B","C","D"]]]},
  trigger:{label:"Trigger · просмотр",ports:["Покой","Движение"],params:[["Состояние",0,0,1,["Покой","Движение"]]]},
  texture:{label:"Текстура",ports:[],params:uv},
  animated:{label:"Animated Texture",ports:[],params:[...uv,["Кадров/с",10,0.01,240],["Повтор",1,0,1,["Один раз","Цикл"]],["Цикл с кадра",1,1,256]]},
  sequence:{label:"MaterialSequence",ports:["A","B","C","D"],params:[
    ["Повтор",1,0,1,["Один раз","Цикл"]],
    ...["A","B","C","D"].flatMap((s,i)=>[[s+" · секунды",i<2?1:0,0,360],[s+" · действие",0,0,1,["Показать","Переход"]]])]},
  checker:{label:"Шахматная сетка",ports:[],params:[["Цвет A","#c0d6dd"],["Цвет B","#245064"],["Клеток",8,1,128]]},
  multiply:{label:"Умножение",ports:["A","B"],params:[["Усиление",1,0,4]]},
  add:{label:"Сложение",ports:["A","B"],params:[["Усиление",1,0,4]]},
  mix:{label:"Смешивание",ports:["A","B","Маска"],params:[["Доля B",0.5,0,1]]},
  channel:{label:"Канал",ports:["Цвет"],params:[["Канал RGBA",3,0,3]]},
  combiner:{label:"Combiner",ports:["A","B","Маска"],params:[["Операция",0,0,3,["Умножить","Сложить","Смешать","Вычесть"]],["Усиление / доля",1,0,4]]},
  combine:{label:"Combiner · RGBA",ports:["A","B","Маска"],params:[
    ["Цвет",5,0,8,["A","B","A × B","A + B","A − B","Смешать по α","A + B × α","RGB маски","Выберите операцию"]],
    ["Альфа",0,0,5,["Маска","A × B","A + B","A","B","Выберите операцию"]],["Усиление RGB",1,0,4],["Инверсия α",0,0,1,["Нет","Да"]]]},
  specular:{label:"Shader · Specular",ports:["Цвет","TexEnvMap","Маска"],params:[["Сила",1,0,16]]},
  overlay:{label:"Combiner · слой",ports:["Цвет","TexPanner / TexEnvMap","Маска"],params:[]},
  scale:{label:"TexScaler",ports:["Цвет"],params:[["Масштаб U",1,-64,64],["Масштаб V",1,-64,64],["Сдвиг U",0,-64,64],["Сдвиг V",0,-64,64]]},
  pan:{label:"TexPanner",ports:["Цвет"],params:[["U / с",0.1,-64,64],["V / с",0,-64,64]]},
  rotate:{label:"TexRotator",ports:["Цвет"],params:[["Оборотов / с",0.1,-16,16]]},
  oscillate:{label:"TexOscillator",ports:["Цвет"],params:[["Частота U",0.1,-64,64],["Частота V",0.1,-64,64],["Амплитуда U",0.05,-64,64],["Амплитуда V",0.05,-64,64],["Фаза U",0,-64,64],["Фаза V",0,-64,64]]},
  wave:{label:"TexOscillator · оси",ports:["Цвет"],params:[
    ...["U","V"].map(k=>["Режим "+k,1,0,3,["Сдвиг","Растяжение","Повтор","Дрожание"]]),
    ...["Частота","Амплитуда","Фаза","Центр"].flatMap((s,i)=>["U","V"].map(k=>[s+" "+k,[1,0.1,0,0.5][i],-64,64]))]},
  spin:{label:"TexRotator · оси",ports:["Цвет"],params:[
    ["Режим",1,0,2,["Фиксированный","Вращение","Колебания"]],
    ...["Yaw","Pitch","Roll","Частота","Амплитуда","Фаза","Центр U","Центр V"].map((s,i)=>[s,[0.1,0,0,1,0.125,0,0.5,0.5][i],-64,64])]},
  userTexture:{label:"UserDefinableMaterial",ports:["Фон","Тест","Замена"],params:[["Показать",0,0,2,["Фон","Тест","Замена"]]]},
  cube:{label:"Cubemap",ports:["+X","−X","+Y","−Y","+Z","−Z"],params:[]},
  coordinates:{label:"TexCoordSource",ports:["Цвет"],params:[["Канал UV",0,0,3,["UV0","UV1","UV2","UV3"]]]},
  vertex:{label:"VertexColor",ports:[],params:[]},
  vertexMix:{label:"Combiner · VertexColor",ports:["A","B","VertexColor"],params:[["Инверсия α",0,0,1,["Нет","Да"]]]},
  envOpacity:{label:"TexEnvMap · прозрачность",ports:["Цвет","TexEnvMap"],params:[]},
  environment:{label:"TexEnvMap · 2D",ports:["Цвет"],params:[["Отражение",1,0,1]]},
  fadeLinear:{label:"FadeColor · линейный",ports:["Цвет"],params:[["Цвет A","#ffffff"],["Цвет B","#ffa455"],["Период, с",2,0.02,360],["Фаза",0,-64,64]]},
  fade:{label:"FadeColor",ports:["Цвет"],params:[["Цвет A","#ffffff"],["Цвет B","#ffa455"],["Период, с",2,0.02,360],["Фаза",0,-64,64]]},
  shader:{label:"Shader",ports:["Цвет"],params:[["Roughness",0.8,0,1],["Metallic",0,0,1]]},
  normal:{label:"Normal Map",ports:["Цвет","Нормали RGB"],params:[["Сила",1,0,4]]},
  emissive:{label:"Emissive",ports:["Цвет"],params:[["Свечение",1,0,16]]},
  blend:{label:"FinalBlend",ports:["Цвет"],params:[["Режим",2,0,4,["Непрозрачный","Вырез","Прозрачность","Сложение","Прозрачность + порог"]],["Порог",0.5,0,1]]},
  output:{label:"Выход",ports:["Цвет","Альфа"],params:[]}
};
// MaterialSequence uses the same bounded texture array as Animated Texture.
// Include the final state for non-looping transitions. Never infer a duration.
export function timeline(node,frame=0){
  const loop=node.values[0],steps=[];
  node.inputs.forEach((id,i)=>{
    if(id!==null)steps.push({id,time:node.values[1+i*2],fade:node.values[2+i*2]});
  });
  const total=steps.reduce((s,r)=>s+r.time,0);
  if(!total)throw Error("MaterialSequence · нет длительности, требуется событие");
  const intervals=Math.min(63,Math.max(2,Math.round(total*15)));
  const clip={count:intervals+(loop?0:1),fps:intervals/total,loopStart:loop?0:-1};
  if(clip.fps<0.01||clip.fps>240)throw Error("MaterialSequence · длительность вне профиля");
  let t=frame/clip.fps,previous=loop?steps.at(-1).id:steps[0].id;
  for(const step of steps){
    if(t<step.time&&frame<intervals)return {clip,type:"mix",inputs:[previous,step.id,null],values:[step.fade?t/step.time:1]};
    previous=step.id;t-=step.time;
  }
  return {clip,type:"mix",inputs:[previous,previous,null],values:[1]};
}
export const limit=48;
export function make(type,id,x,y,inputs=[]){
  return {type,id,x,y,values:types[type].params.map(p=>p[1]),inputs:types[type].ports.map((_,i)=>inputs[i]??null)};
}
export function fresh(name="Новый материал"){
  return {schema:1,name,size:512,nodes:[make("color",1,48,96),make("output",2,354,96,[1])]};
}
export function plan(doc){
  const check=(ok,msg="Повреждён граф материала")=>{if(!ok)throw Error(msg)};
  check(doc?.schema===1&&typeof doc.name==="string"&&doc.name.trim()&&doc.name.length<=80&&
    [256,512,1024].includes(doc.size)&&Array.isArray(doc.nodes)&&doc.nodes.length<=limit);
  const nodes=new Map(),active=new Set(),visited=new Set(),order=[];
  let output;
  for(const n of doc.nodes){
    check(n&&Object.hasOwn(types,n.type)&&Number.isSafeInteger(n.id)&&n.id>0&&!nodes.has(n.id));
    check([n.x,n.y].every(v=>Number.isFinite(v)&&Math.abs(v)<=32000));
    const {params,ports}=types[n.type];
    check(Array.isArray(n.values)&&params.length===n.values.length&&Array.isArray(n.inputs)&&ports.length===n.inputs.length);
    params.forEach(([,d,min,max,choices],i)=>{
      const v=n.values[i];
      if(choices)check(Number.isInteger(v));
      check(typeof d==="string"?typeof v==="string"&&/^#[a-f0-9]{6}$/i.test(v):Number.isFinite(v)&&v>=min&&v<=max,"Проверьте значения узла");
    });
    if(["channel","checker"].includes(n.type))check(Number.isInteger(n.values.at(-1)));
    if(n.type==="animated"){
      check(Array.isArray(n.frames)&&n.frames.length>=2&&n.frames.length<=256&&
        n.frames.every(id=>typeof id==="string"&&/^[a-f0-9]{64}$/.test(id)),"Выберите анимацию из Content");
      check(Number.isInteger(n.values[7])&&n.values[7]<=n.frames.length,"Проверьте начало цикла");
    }
    if(n.type==="fire")check(n.ramp==null||typeof n.ramp==="string"&&/^[a-f0-9]{2048}$/.test(n.ramp),"Повреждена палитра FireTexture");
    if(n.type==="texture")check(typeof n.image==="string"&&/^[a-f0-9]{64}$/.test(n.image),"Выберите текстуру");
    if(n.type==="output"){check(!output,"Допускается один выход");output=n;}
    nodes.set(n.id,n);
  }
  check(output,"Нужен узел выхода");
  function visit(n,used){
    if(visited.has(n.id))return;
    check(!active.has(n.id),"Цикл в графе");
    active.add(n.id);
    if(used&&n.type==="combine")check(n.values[0]!==8&&n.values[1]!==5,"Выберите операции цвета и альфы в Combiner");
    n.inputs.forEach((id,i)=>{
      if(id===null){
        check(!used||(n.type==="userTexture"&&i!==0&&i!==n.values[0])||(n.type==="step"&&i>=2&&i!==n.values[0])||(n.type==="sequence"&&i>=2&&!n.values[1+2*i]&&!n.inputs.slice(i+1).some(Boolean))||(n.type==="combine"&&i===2&&n.values[0]<5&&n.values[1]!==0)||(["mix","combiner"].includes(n.type)&&i===2)||(n.type==="output"&&i===1),
          types[n.type].label+" · подключите вход «"+types[n.type].ports[i]+"»");
      }else{
        const child=nodes.get(id);
        check(child&&child!==output,"Недопустимая связь");
        visit(child,used);
      }
    });
    active.delete(n.id);
    visited.add(n.id);
    if(used)order.push(n);
  }
  visit(output,true);
  for(const n of doc.nodes)visit(n,false);
  return order;
}
export function connect(doc,source,target,index){
  const byId=new Map(doc.nodes.map(n=>[n.id,n]));
  const node=byId.get(target),from=byId.get(source);
  if(!node||!from||from.type==="output"||index<0||index>=node.inputs.length)throw Error("Недопустимая связь");
  const seen=new Set();
  function upstream(id){
    if(id===target)throw Error("Цикл в графе");
    if(id===null||seen.has(id))return;
    seen.add(id);
    byId.get(id).inputs.forEach(upstream);
  }
  upstream(source);
  node.inputs[index]=source;
}


// Nested branches need independent UV transforms. Compile a bounded periodic
// sample only for affine chains ending at a texture. Never move a transform
// across a mix, or silently apply it to another use of the same texture.
const localUV=["scale","pan","oscillate","wave","rotate","spin"];
function branchMaps(nodes){
  const by=new Map(nodes.map(n=>[n.id,n])),rates=[];
  const used=new Set(nodes.flatMap(n=>localUV.includes(n.type)?[]:n.inputs));
  const result=[];
  for(const node of nodes){
    if(!localUV.includes(node.type)){result.push(node);continue;}
    if(!used.has(node.id))continue;
    let t=node;
    const transforms=[];
    while(localUV.includes(t.type)){
      transforms.push(t);
      const v=t.values;
      if(t.type==="pan")rates.push(...v);
      if(t.type==="rotate")rates.push(v[0]);
      if(t.type==="spin")rates.push(v[0]===1?v[1]:v[0]===2?v[4]:0);
      if(t.type==="oscillate")rates.push(v[0],v[1]);
      if(t.type==="wave"){
        if(v[0]===3||v[1]===3)throw Error("Дрожание требует отдельного слоя");
        rates.push(v[2],v[3]);
      }
      t=by.get(t.inputs[0]);
    }
    if(t.type!=="texture")throw Error("Для вложенного движения нужна отдельная карта");
    result.push({...t,id:node.id,type:"sampleUV",transforms});
  }
  // A shared input can also be used by an unmodified branch.
  const output=result.filter(n=>used.has(n.id)||n.type==="output");
  const max=Math.max(0,...rates.map(Math.abs));
  if(max<1e-7)return {nodes:output.map(n=>sampleUV(n,0))};
  let period=0;
  for(let i=1;i<=256;i++){
    const seconds=i/max;
    if(seconds>60)break;
    if(rates.every(v=>Math.abs(v*seconds-Math.round(v*seconds))<0.0001)){period=seconds;break;}
  }
  if(!period||period<1/15||max*period>16)throw Error("Нет общего периода UV в пределах бюджета");
  const count=Math.min(32,Math.max(8,Math.ceil(period*12)));
  return {nodes:output,clip:{count,fps:count/period,loopStart:0}};
}

export function sampleUV(node,seconds){
  if(node.type!=="sampleUV")return node;
  const tau=Math.PI*2;
  let [su,sv,u,v,deg]=node.values;
  for(const n of [...node.transforms].reverse()){
    const a=n.values;
    if(n.type==="pan"){u+=su*a[0]*seconds;v+=sv*a[1]*seconds;}
    if(n.type==="scale"){u+=su*a[2];v+=sv*a[3];su*=a[0];sv*=a[1];}
    if(n.type==="oscillate"||n.type==="wave"){
      const wave=n.type==="wave",k=wave?2:0;
      for(let i=0;i<2;i++){
        const mode=wave?a[i]:0;
        const d=a[k+2+i]*Math.sin(tau*(seconds*a[k+i]+a[k+4+i]));
        const scale=mode===2?Math.abs(d):d;
        const delta=mode?(0.5-a[8+i])*scale:d;
        if(i){v+=sv*delta;if(mode)sv*=1+scale;}
        else {u+=su*delta;if(mode)su*=1+scale;}
      }
    }
    if(n.type==="rotate"||n.type==="spin"){
      if(su!==sv)throw Error("Вложенный поворот требует равномерного масштаба");
      const spin=n.type==="spin";
      const angle=tau*(spin?a[0]===1?a[1]*seconds:a[1]+(a[0]===2?a[5]*Math.sin(tau*(a[4]*seconds+a[6])):0):a[0]*seconds);
      const x=spin?a[7]-0.5:0,y=spin?a[8]-0.5:0;
      u+=su*(x*(1-Math.cos(angle))+y*Math.sin(angle));
      v+=sv*(y*(1-Math.cos(angle))-x*Math.sin(angle));
      deg+=angle*360/tau;
    }
  }
  if(Math.max(Math.abs(su),Math.abs(sv))>360)throw Error("Масштаб UV вне профиля");
  return {...node,type:"texture",values:[su,sv,u%1,v%1,deg%360]};
}

// Dynamic nodes describe one surface, after the static colour and alpha DAG.
// UV order is explicit, so moving a node never silently changes its meaning.
export const stages=["scale","rotate","oscillate","pan","environment","overlay","specular","envOpacity","fade","normal","shader","emissive","blend"];
const motionTypes=["wave","spin"];
const fades=["fade","fadeLinear"];
export function lower(doc){
  let active=plan(doc);
  // Select before UV analysis. The user can switch inputs without losing the other two.
  const selector=n=>["userTexture","step","trigger"].includes(n.type);
  if(active.some(selector)){
    const selected=new Map(),pick=id=>selected.get(id)??id;
    for(const n of active)if(selector(n))selected.set(n.id,pick(n.inputs[n.values[0]]));
    doc={...doc,nodes:active.filter(n=>!selected.has(n.id)).map(n=>({...n,inputs:n.inputs.map(pick)}))};
    active=plan(doc);
  }
  const aliases=new Map(),channels=new Set();
  // Track source channels before removing aliases, including shared texture nodes.
  const nodes=new Map(active.map(n=>[n.id,n])),seen=new Set();
  function visit(id,channel){
    if(id==null||seen.has(id+":"+channel))return;
    seen.add(id+":"+channel);
    const node=nodes.get(id);
    if(node.type==="coordinates"){
      if(channel!=null&&node.values[0]!==channel)throw Error("Конфликт UV в цепочке");
      channel=node.values[0];
    }
    if(["texture","animated","checker"].includes(node.type))channels.add(channel??0);
    for(const input of node.inputs)visit(input,channel);
  }
  visit(active.at(-1).id);
  let uvChannel=[...channels][0]??0,secondaryUV,maskUV,missingUV;
  const required=[...channels];
  function channelOf(id){
    seen.clear();channels.clear();visit(id);
    return channels.size===1?[...channels][0]:null;
  }
  const resolve=id=>aliases.get(id)??id;
  for(const n of active)if(n.type==="coordinates"){
    aliases.set(n.id,resolve(n.inputs[0]));
  }
  if(aliases.size)doc={...doc,nodes:active.filter(n=>!aliases.has(n.id)).map(n=>({...n,inputs:n.inputs.map(resolve)}))};
  const order=plan(doc),out=order.at(-1),by=new Map(order.map(n=>[n.id,n]));
  let id=out.inputs[0],normal=null,stage=stages.length;
  let layers,second,mask,reflection;
  const p=[0,0,0,0, 1,1,0,0, 0,0,0,0, 1,1,1,0, 1,1,1,0, 0.8,0,0,0, 0,0,-1,0.5];
  const rgb=s=>s.slice(1).match(/../g).map(x=>parseInt(x,16)/255);
  let alphaId=out.inputs[1],motion,projectedOpacity,maskedFade=false;
  function tint(n){
    const [a,b,period,phase]=n.values;
    if(p[15])throw Error("Допускается один FadeColor на поверхность");
    p.splice(12,8,...rgb(a),(n.type==="fadeLinear"?-1:1)/period,...rgb(b),phase);
  }
  while(stages.includes(by.get(id).type)||motionTypes.includes(by.get(id).type)||by.get(id).type==="fadeLinear"){
    const n=by.get(id),v=n.values,i=stages.indexOf(motionTypes.includes(n.type)?"oscillate":n.type==="fadeLinear"?"fade":n.type);
    const innerProjection=motion&&["environment","specular"].includes(n.type)&&!p[3]&&!layers;
    if(i>=stage&&!innerProjection)throw Error("Порядок к выходу · "+stages.map(t=>types[t].label).join(" → "));
    stage=Math.min(i,stage);
    switch(n.type){
      case "wave":
      case "spin":motion=n;break;
      case "scale":p.splice(4,4,...v);break;
      case "pan":p.splice(0,2,...v);break;
      case "rotate":p[2]=v[0];break;
      case "oscillate":p.splice(8,4,...v.slice(0,4));p.splice(24,2,...v.slice(4));break;
      case "envOpacity":{
        const env=by.get(n.inputs[1]);
        if(layers||env.type!=="environment"||env.values[0]!==1)throw Error("Для прозрачности нужен отдельный TexEnvMap");
        layers=[-11,0,2,0];second=env.inputs[0];break;
      }
      case "environment":p[3]=v[0];break;
      case "specular":
      case "overlay":{
        if(n.type==="specular"&&layers?.[0]===-11){
          projectedOpacity=second;
        }else if(layers){
          if(n.type!=="overlay"||layers[0]!==-1)throw Error("Недопустимая комбинация слоёв");
          reflection={second,mask,strength:layers[1]};
        }
        const src=by.get(n.inputs[1]);
        if(n.type==="specular"){
          if(src.type!=="environment")throw Error("Для отражения подключите TexEnvMap");
          layers=[-1,v[0],3,0];
        }else if(src.type==="pan")layers=[-2,src.values[0],3,src.values[1]];
        else if(src.type==="environment")layers=[-3,0,3,0];
        else throw Error("Для второго слоя подключите TexPanner или TexEnvMap");
        if(src.type==="environment"&&src.values[0]!==1)throw Error("Для отдельного слоя TexEnvMap установите отражение 1");
        second=src.inputs[0];mask=n.inputs[2];break;
      }
      case "fadeLinear":
      case "fade":tint(n);break;
      case "normal":normal=n.inputs[1];p[23]=v[0];break;
      case "shader":p.splice(20,2,...v);break;
      case "emissive":p[22]=v[0];break;
      case "blend":p.splice(26,2,...v);break;
    }
    id=n.inputs[0];
  }
  if(reflection){
    if(p[3])throw Error("Для двух слоёв нужны исходные UV основной карты");
    p[3]=reflection.strength/16;
    layers=[layers[0]===-2?-5:-6,layers[1],5,layers[3]];
  }
  if(projectedOpacity)layers=[-19,layers[1],4,0];
  // Single texture motion uses the same 28 scalars as static surfaces.
  // Store pivots instead of pan, and keep an optional specular pair separate.
  if(motion){
    if(layers&&layers[0]!==-1||p[0]||p[1]||p[2]||p[10]||p[11])throw Error("Для движения по осям требуется отдельная развёртка");
    const v=motion.values,amount=layers?.[1]??0,count=layers?3:1;
    if(motion.type==="wave"){
      layers=[-12,v[0]+4*v[1],count,amount];
      p.splice(8,4,...v.slice(2,6));p.splice(24,2,...v.slice(6,8));
    }else{
      layers=[-13,v[0],count,amount];
      p[2]=v[1];p.splice(8,4,...v.slice(2,6));p[24]=v[6];
    }
    p.splice(0,2,...v.slice(-2));
  }
  const channel=by.get(alphaId);
  if(channel?.type==="channel"&&channel.values[0]===3&&by.get(channel.inputs[0]).type==="vertex"){
    if(layers)throw Error("Для альфы вершин требуется отдельный слой");
    layers=[-15,0,1,0];alphaId=null;
  }
  const base=by.get(id);
  // A pair can be followed by a reflection and its own mask. Keep all four
  // samples independent, including when two inputs share a source texture.
  function pair(mode,k){
    reflection={second,mask,strength:layers[1]};
    layers=[mode,k,4,reflection.strength];
    [id,second]=base.inputs;mask=null;
  }
  if(required.length<=1&&base.type==="vertexMix"&&layers?.[0]===-1&&by.get(base.inputs[2]).type==="vertex"){
    pair(-16,base.values[0]);
  }
  if(required.length<=1&&base.type==="combine"&&(!layers||layers[0]===-1)){
    const [op,alpha,gain,invert]=base.values,b=by.get(base.inputs[1]);
    if(op===5&&alpha===3&&gain===1&&fades.includes(b.type)){
      tint(b);maskedFade=true;
      if(layers)reflection={second,mask,strength:layers[1]};
      layers=[-14,invert,reflection?5:3,reflection?.strength??0];
      id=base.inputs[0];second=b.inputs[0];mask=base.inputs[2];
    }else if((op===2||op===3)&&alpha===3&&gain===1&&b.type==="pan"){
      if(layers){
        if(p[3])throw Error("Конфликт отражений");
        reflection={second,mask,strength:layers[1]};p[3]=layers[1]/16;
      }
      layers=[op===2?-20:-21,b.values[0],reflection?4:2,b.values[1]];
      id=base.inputs[0];second=b.inputs[0];mask=null;
    }
  }
  if(required.length>1){
    const [a,b,m]=nodes.get(base.id).inputs.map(channelOf);
    const [op,alpha,gain,invert]=base.values;
    const alphaUV=channelOf(out.inputs[1]);
    const sameAlpha=!out.inputs[1]||alphaUV===a;
    if(layers?.[0]===-1&&required.length===2&&!normal){
      const maskChannel=channelOf(mask);
      if(a!=null&&b!=null&&a!==b&&sameAlpha&&(maskChannel===a||maskChannel==null&&!channels.size)){
        if(base.type==="combine"&&op===2&&alpha===3)pair(-18,gain);
        if(base.type==="vertexMix"&&by.get(base.inputs[2]).type==="vertex")pair(-17,op);
        if(reflection){uvChannel=a;secondaryUV=b;}
      }else if(base.type==="texture"&&maskChannel!=null&&maskChannel!==channelOf(id)&&(!out.inputs[1]||alphaUV===channelOf(id))){
        uvChannel=channelOf(id);secondaryUV=maskChannel;
        layers=[-22,layers[1],3,0];
      }
    }
    if(!layers&&!normal&&sameAlpha&&required.length<=3&&a!=null&&b!=null){
      if(base.type==="combine"&&alpha===3&&op===2&&a!==b)layers=[-8,gain,2,0];
      if(base.type==="combine"&&alpha===3&&op===5&&m!=null){
        if(m!==a&&m!==b)maskUV=m;
        layers=[-9,gain===1?invert:2+gain+5*invert,3,maskUV!=null?2:+(m===b)];mask=base.inputs[2];
      }
      if(base.type==="vertexMix"&&by.get(base.inputs[2]).type==="vertex")layers=[-10,op,2,0];
      if(layers){
        uvChannel=a;secondaryUV=b;
        [id,second]=base.inputs;
      }
    }
    if(secondaryUV==null)missingUV=required;
  }
  if(secondaryUV==null&&layers?.[0]!==-16&&(base.type==="vertexMix"||base.type==="vertex")){
    if(layers)throw Error("VertexColor требует отдельного профиля");
    if(base.type==="vertexMix"){
      if(by.get(base.inputs[2]).type!=="vertex")throw Error("Подключите VertexColor");
      layers=[-4,base.values[0],2,0];
      [id,second]=base.inputs;
    }else{
      if(out.inputs[1])throw Error("VertexColor уже содержит альфу");
      layers=[-7,0,1,0];
    }
  }
  let sampled;
  function bake(color,alpha,branches=false){
    let nodes=plan({...doc,nodes:doc.nodes.map(n=>n===out?{...out,inputs:[color,alpha]}:n)});
    if(branches&&nodes.some(n=>localUV.includes(n.type))&&nodes.some(n=>["combine","multiply","add","mix","combiner"].includes(n.type))){
      const baked=branchMaps(nodes);sampled=baked.clip;
      nodes=baked.nodes;
      if(sampled)for(const n of nodes)if(n.type==="sampleUV"){
        n.fps=sampled.fps;
        for(let i=0;i<sampled.count;i++)sampleUV(n,i/sampled.fps);
      }
    }
    return nodes.map(n=>{
      if(stages.includes(n.type)||motionTypes.includes(n.type)||n.type==="fadeLinear")throw Error(types[n.type].label+" · подключите после смешивания, перед выходом");
      if(n.type==="vertex"&&layers?.[0]===-7&&n.id===id)return {...n,type:"color",values:["#ffffff",1]};
      if(n.type==="vertex"||n.type==="vertexMix")throw Error("Используйте VertexColor как маску Combiner или цвет поверхности");
      if(n.type==="cube"&&n.inputs.some(i=>!["texture","animated"].includes(by.get(i).type)))throw Error("Для каждой грани Cubemap подключите текстуру");
      if(n.type!=="combiner")return n;
      const [op,k]=n.values;
      if(op!==2&&n.inputs[2]!=null)throw Error("Маска доступна в режиме смешивания");
      if(op===2&&k>1)throw Error("Доля смешивания от 0 до 1");
      return {...n,type:["multiply","add","mix","subtract"][op],values:[k]};
    });
  }
  let color=bake(id,alphaId,true);
  const map=normal===null?null:bake(normal,null);
  if(map?.some(n=>["animated","sequence","fire"].includes(n.type)))throw Error("Для нормалей нужна статичная карта");
  let animation=sampled;
  if(color.some(n=>n.type==="fire")){
    if(sampled)throw Error("Для FireTexture требуется отдельный цикл");
    animation={count:16,fps:16,loopStart:0};
  }
  for(const node of color)if(["animated","sequence"].includes(node.type)){
    const clip=node.type==="sequence"?timeline(node).clip:{count:node.frames.length,fps:node.values[5],loopStart:node.values[6]?node.values[7]-1:-1};
    if(animation&&JSON.stringify(animation)!==JSON.stringify(clip))throw Error("Синхронизируйте количество кадров, скорость и повтор");
    animation=clip;
  }
  // A triggered wave over AnimNext uses its existing clock. Bake each UV
  // sample into the matching frame instead of reserving a second array.
  if(layers?.[0]===-12&&layers[2]===1&&animation&&color.length===2&&color[0].type==="animated"&&!p[3]){
    const tex=color[0];
    const uvFrames=tex.frames.map((_,i)=>sampleUV({...tex,type:"sampleUV",transforms:[motion]},i/animation.fps).values);
    color=[{...tex,type:"waveFrames",uvFrames},color[1]];
    sampled=animation;
    layers=undefined;
    for(const i of [0,1,8,9,10,11,24,25])p[i]=0;
  }
  let extra;
  if(layers){
    // Put the scalar red channel into linear alpha, independent of sRGB decoding.
    extra=second==null?[]:[bake(second,null)];
    if(mask!=null)extra.push(bake(mask,layers[0]===-9||maskedFade?null:mask));
    if(projectedOpacity)extra.push(bake(projectedOpacity,null));
    if(reflection)extra.push(bake(reflection.second,null),bake(reflection.mask,reflection.mask));
    // A loop and its static reflection share one array. The last two
    // slices are always the environment and its mask, never animation frames.
    if(animation&&animation.loopStart===0&&animation.count<=64&&layers[0]===-1&&
      !extra.some(nodes=>nodes.some(n=>["animated","sequence","fire"].includes(n.type)))){
      const frame=i=>color.map(n=>n.type==="sampleUV"?sampleUV(n,i/n.fps):n.type==="fire"?{...n,phase:i/animation.count}:
        n.type==="sequence"?{...n,...timeline(n,i)}:n.type==="animated"?{...n,type:"texture",image:n.frames[i],values:n.values.slice(0,5)}:n);
      layers=[-23,animation.fps,animation.count+2,layers[1]];
      const frames=Array.from({length:animation.count},(_,i)=>frame(i));
      color=frames.shift();extra=[...frames,...extra];animation=undefined;
    }
    if(animation||extra.some(nodes=>nodes.some(n=>["animated","sequence"].includes(n.type)||n.type==="fire"&&n.phase==null)))
      throw Error("Второй слой и Animated Texture требуют разных массивов");
  }
  return {color,normal:map,...(sampled?{sampled}:{}),...(missingUV?{missingUV}:{}),...(uvChannel?{uvChannel}:{}),
    ...(secondaryUV!=null?{secondaryUV}:{}),...(maskUV!=null?{maskUV}:{}),...(layers?{layers,extra}:{}),profile:stage===stages.length&&!animation&&!layers?null:p,...(animation?{animation}:{})};
}
