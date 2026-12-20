// The versioned graph is shared between the local editor and its server.
// No expressions or shader source are accepted from material documents.
export const types={
  color:{label:"Цвет",ports:[],params:[["Цвет","#38cbb0"],["Альфа",1,0,1]]},
  texture:{label:"Текстура",ports:[],params:[["Масштаб U",1,-64,64],["Масштаб V",1,-64,64],["Сдвиг U",0,-64,64],["Сдвиг V",0,-64,64],["Поворот °",0,-360,360]]},
  checker:{label:"Шахматная сетка",ports:[],params:[["Цвет A","#c0d6dd"],["Цвет B","#245064"],["Клеток",8,1,128]]},
  multiply:{label:"Умножение",ports:["A","B"],params:[["Усиление",1,0,4]]},
  add:{label:"Сложение",ports:["A","B"],params:[["Усиление",1,0,4]]},
  mix:{label:"Смешивание",ports:["A","B","Маска"],params:[["Доля B",0.5,0,1]]},
  channel:{label:"Канал",ports:["Цвет"],params:[["Канал RGBA",3,0,3]]},
  output:{label:"Выход",ports:["Цвет","Альфа"],params:[]}
};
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
    params.forEach(([,d,min,max],i)=>{
      const v=n.values[i];
      check(typeof d==="string"?typeof v==="string"&&/^#[a-f0-9]{6}$/i.test(v):Number.isFinite(v)&&v>=min&&v<=max,"Проверьте значения узла");
    });
    if(["channel","checker"].includes(n.type))check(Number.isInteger(n.values.at(-1)));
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
        check(!used||(n.type==="mix"&&i===2)||(n.type==="output"&&i===1),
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
