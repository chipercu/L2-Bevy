// The versioned graph is shared between the local editor and its server.
// No expressions or shader source are accepted from material documents.
export function frameAt({count,fps,loopStart},seconds){
  const tick=Math.max(0,Math.floor(seconds*fps));
  return tick<count?tick:loopStart<0?count-1:loopStart+(tick-loopStart)%(count-loopStart);
}
const uv=[["Масштаб U",1,-64,64],["Масштаб V",1,-64,64],["Сдвиг U",0,-64,64],["Сдвиг V",0,-64,64],["Поворот °",0,-360,360]];
export const types={
  color:{label:"Цвет",ports:[],params:[["Цвет","#38cbb0"],["Альфа",1,0,1]]},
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
    ["Цвет",5,0,7,["A","B","A × B","A + B","A − B","Смешать по α","A + B × α","RGB маски"]],
    ["Альфа",0,0,4,["Маска","A × B","A + B","A","B"]],["Усиление RGB",1,0,4],["Инверсия α",0,0,1,["Нет","Да"]]]},
  specular:{label:"Shader · Specular",ports:["Цвет","TexEnvMap","Маска"],params:[["Сила",1,0,16]]},
  overlay:{label:"Combiner · слой",ports:["Цвет","TexPanner / TexEnvMap","Маска"],params:[]},
  scale:{label:"TexScaler",ports:["Цвет"],params:[["Масштаб U",1,-64,64],["Масштаб V",1,-64,64],["Сдвиг U",0,-64,64],["Сдвиг V",0,-64,64]]},
  pan:{label:"TexPanner",ports:["Цвет"],params:[["U / с",0.1,-64,64],["V / с",0,-64,64]]},
  rotate:{label:"TexRotator",ports:["Цвет"],params:[["Оборотов / с",0.1,-16,16]]},
  oscillate:{label:"TexOscillator",ports:["Цвет"],params:[["Частота U",0.1,-64,64],["Частота V",0.1,-64,64],["Амплитуда U",0.05,-64,64],["Амплитуда V",0.05,-64,64],["Фаза U",0,-64,64],["Фаза V",0,-64,64]]},
  cube:{label:"Cubemap",ports:["+X","−X","+Y","−Y","+Z","−Z"],params:[]},
  coordinates:{label:"TexCoordSource",ports:["Цвет"],params:[["Канал UV",0,0,3,["UV0","UV1","UV2","UV3"]]]},
  vertex:{label:"VertexColor",ports:[],params:[]},
  vertexMix:{label:"Combiner · VertexColor",ports:["A","B","VertexColor"],params:[["Инверсия α",0,0,1,["Нет","Да"]]]},
  envOpacity:{label:"TexEnvMap · прозрачность",ports:["Цвет","TexEnvMap"],params:[]},
  environment:{label:"TexEnvMap · 2D",ports:["Цвет"],params:[["Отражение",1,0,1]]},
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
    if(n.type==="texture")check(typeof n.image==="string"&&/^[a-f0-9]{64}$/.test(n.image),"Выберите текстуру");
    if(n.type==="output"){check(!output,"Допускается один выход");output=n;}
    nodes.set(n.id,n);
  }
  check(output,"Нужен узел выхода");
  function visit(n,used){
    if(visited.has(n.id))return;
    check(!active.has(n.id),"Цикл в графе");
    active.add(n.id);
    n.inputs.forEach((id,i)=>{
      if(id===null){
        check(!used||(n.type==="sequence"&&i>=2&&!n.values[1+2*i]&&!n.inputs.slice(i+1).some(Boolean))||(n.type==="combine"&&i===2&&n.values[0]<5&&n.values[1]!==0)||(["mix","combiner"].includes(n.type)&&i===2)||(n.type==="output"&&i===1),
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

// Dynamic nodes describe one surface, after the static colour and alpha DAG.
// UV order is explicit, so moving a node never silently changes its meaning.
export const stages=["scale","rotate","oscillate","pan","environment","overlay","specular","envOpacity","fade","normal","shader","emissive","blend"];
export function lower(doc){
  const active=plan(doc);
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
  while(stages.includes(by.get(id).type)){
    const n=by.get(id),v=n.values,i=stages.indexOf(n.type);
    if(i>=stage)throw Error("Порядок к выходу · "+stages.map(t=>types[t].label).join(" → "));
    stage=i;
    switch(n.type){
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
        if(layers){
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
      case "fade":p.splice(12,8,...rgb(v[0]),1/v[2],...rgb(v[1]),v[3]);break;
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
  const base=by.get(id);
  if(required.length>1){
    const [a,b,m]=nodes.get(base.id).inputs.map(channelOf);
    const [op,alpha,gain,invert]=base.values;
    if(!layers&&!normal&&!out.inputs[1]&&required.length<=3&&a!=null&&b!=null){
      if(base.type==="combine"&&alpha===3&&op===2&&a!==b)layers=[-8,gain,2,0];
      if(base.type==="combine"&&alpha===3&&op===5&&gain===1&&m!=null){
        if(m!==a&&m!==b)maskUV=m;
        layers=[-9,invert,3,maskUV!=null?2:+(m===b)];mask=base.inputs[2];
      }
      if(base.type==="vertexMix"&&by.get(base.inputs[2]).type==="vertex")layers=[-10,op,2,0];
      if(layers){
        uvChannel=a;secondaryUV=b;
        [id,second]=base.inputs;
      }
    }
    if(secondaryUV==null)missingUV=required;
  }
  if(secondaryUV==null&&(base.type==="vertexMix"||base.type==="vertex")){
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
  function bake(color,alpha){
    const nodes=plan({...doc,nodes:doc.nodes.map(n=>n===out?{...out,inputs:[color,alpha]}:n)});
    return nodes.map(n=>{
      if(stages.includes(n.type))throw Error(types[n.type].label+" · подключите после смешивания, перед выходом");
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
  const color=bake(id,out.inputs[1]),map=normal===null?null:bake(normal,null);
  if(map?.some(n=>["animated","sequence"].includes(n.type)))throw Error("Для нормалей нужна статичная карта");
  let animation;
  for(const node of color)if(["animated","sequence"].includes(node.type)){
    const clip=node.type==="sequence"?timeline(node).clip:{count:node.frames.length,fps:node.values[5],loopStart:node.values[6]?node.values[7]-1:-1};
    if(animation&&JSON.stringify(animation)!==JSON.stringify(clip))throw Error("Синхронизируйте количество кадров, скорость и повтор");
    animation=clip;
  }
  let extra;
  if(layers){
    // Put the scalar red channel into linear alpha, independent of sRGB decoding.
    extra=second==null?[]:[bake(second,null)];
    if(mask!=null)extra.push(bake(mask,layers[0]===-9?null:mask));
    if(reflection)extra.push(bake(reflection.second,null),bake(reflection.mask,reflection.mask));
    if(animation||extra.some(nodes=>nodes.some(n=>["animated","sequence"].includes(n.type))))
      throw Error("Второй слой и Animated Texture требуют разных массивов");
  }
  return {color,normal:map,...(missingUV?{missingUV}:{}),...(uvChannel?{uvChannel}:{}),
    ...(secondaryUV!=null?{secondaryUV}:{}),...(maskUV!=null?{maskUV}:{}),...(layers?{layers,extra}:{}),profile:stage===stages.length&&!animation&&!layers?null:p,...(animation?{animation}:{})};
}
