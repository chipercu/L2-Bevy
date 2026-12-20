import {fresh,make,lower,limit} from "./material-model.mjs";

export const columnStep=272;

// Copy supported links into an independent document. Never mutate the registry.
export async function importGraph(root,registry,load,source){
  const graph=fresh((root.path.split(".").at(-1)+" · копия").slice(0,80));
  graph.origin=root.path;
  graph.sourceId=root.id;
  graph.nodes=[];
  const notes=new Set(),visiting=new Set(),cache=new Map();
  function add(type,inputs=[],values){
    if(graph.nodes.length>=limit)throw Error("Граф больше 48 узлов");
    const n=make(type,graph.nodes.length+1,0,0,inputs);
    if(values)n.values=values;
    graph.nodes.push(n);
    return n;
  }
  const tag=(n,k)=>n.ir?.tags?.find(t=>t.name===k);
  const child=(n,k)=>registry.get(n.links.find(l=>l.property===k)?.targetId);
  const hex=([b,g,r])=>"#"+[r,g,b].map(c=>c.toString(16).padStart(2,"0")).join("");
  const note=(n,msg)=>notes.add(n.path.split(".").at(-1)+" · "+msg);
  let blend=null,opacity=null,shader=false,fade;
  async function walk(n){
    if(!n)throw Error("Не найден вход материала");
    if(visiting.has(n.id)||visiting.size>=limit)throw Error("Проверьте циклы и глубину графа");
    if(cache.has(n.id))return cache.get(n.id);
    visiting.add(n.id);
    const read=k=>tag(n,k)?.value;
    const link=k=>child(n,k);
    let result;
    const used=new Set();
    const take=k=>{used.add(k);return link(k);};
    if(n.kind==="texture"){
      const sample=await load(n);
      const t=add(sample.frames?"animated":"texture");
      t.label=n.path;
      if(sample.frames){t.frames=sample.frames;t.values.splice(5,3,sample.fps,+sample.loop,sample.loopStart+1);}
      else t.image=sample.image;
      result=t.id;
    }else if(n.kind==="material"&&n.ir?.status&&n.ir.status!=="linked"){
      throw Error("Проверьте исходные связи "+n.path+" · "+n.ir.status);
    }else switch(n.ir?.op){
      case "shader":{
        const diffuse=take("Diffuse");
        result=await walk(diffuse);shader=true;
        const mask=take("Opacity");
        if(mask){
          if(read("AlphaTest")===true){
            const ref=read("AlphaRef");
            const explicit=Number.isInteger(ref)&&ref>=0&&ref<=255;
            blend??=[1,explicit?ref/255:0.5];
            if(!explicit)note(n,"нет AlphaRef, временный порог 0,5 для редактирования");
          }else blend??=[2,0.5];
          if(mask!==diffuse)opacity=add("channel",[await walk(mask)],[3]).id;
        }
        if(read("TreatAsTwoSided")===false||read("TwoSided")===false)
          note(n,"поверхность редактора двусторонняя");
        if(read("OutputBlending")!=null)note(n,"OutputBlending · проверьте режим вручную");
        break;
      }
      case "blend":{
        const frame=read("FrameBufferBlending");
        const mode=({0:0,2:2,8:3})[frame];
        if(mode==null)note(n,"нет подтверждённого режима FinalBlend");
        else blend??=[mode,0.5];
        result=await walk(take("Material"));
        break;
      }
      case "pan":{
        const v=read("PanDirection"),rate=read("PanRate");
        const input=await walk(take("Material"));
        if(v?.[0]===0&&v[2]===0&&Number.isFinite(rate)){
          const a=v[1]*Math.PI/32768;
          result=add("pan",[input],[Math.cos(a)*rate,Math.sin(a)*rate]).id;
          note(n,"проекция направления на UV требует сверки");
        }else{
          result=add("pan",[input],[0,0]).id;
          note(n,"нет направления или скорости, движение выключено");
        }
        break;
      }
      case "combine":{
        const op=({CO_Multiply:0,CO_Add:1,CO_Subtract:3})[tag(n,"CombineOperation")?.symbol];
        if(op==null)throw Error("Неизвестная операция Combiner");
        const a=await walk(take("Material1")),b=take("Material2");
        const gain=read("Modulate4X")?4:read("Modulate2X")?2:1;
        if(op===0&&b?.ir?.op==="fade"){
          const value=k=>tag(b,k)?.value;
          if(!value("Color1")||!value("Color2")||!value("FadePeriod"))throw Error("Не хватает параметров FadeColor");
          fade=[hex(value("Color1")),hex(value("Color2")),value("FadePeriod"),value("FadePhase")??0];
          note(b,"плавная смена RGB, фаза и альфа требуют сверки");
          const white=add("color",[],["#ffffff",1]);
          result=add("combiner",[a,white.id],[op,gain]).id;
        }else result=add("combiner",[a,await walk(b)],[op,gain]).id;
        if(read("AlphaOperation")!=null)note(n,"альфа Combiner требует сверки");
        break;
      }
      default:throw Error("Для "+n.classPath+" нет подтверждённого преобразования");
    }
    for(const l of n.links)if(!used.has(l.property))note(n,"пропущен вход "+l.property);
    visiting.delete(n.id);cache.set(n.id,result);
    return result;
  }
  let id;
  if(source?.program){
    const {tint,motion,kind}=source.program;
    const tex=add("texture");tex.image=(await load(source)).image;tex.label=source.name;
    const [r,g,b,a]=tint;
    const c=add("color",[],[hex([b,g,r].map(v=>Math.round(255*v))),a]);
    id=add("multiply",[tex.id,c.id]).id;
    if(kind==="wavePreview"){
      id=add("oscillate",[id],[motion[0],motion[1],motion[4],motion[5],motion[2],motion[3]]).id;
      note(root,"только слой воды V252, без отражения");
    }
    if(kind==="panAlpha"||kind==="staticPanPreview"){
      id=add("pan",[id],motion.slice(0,2)).id;
      if(kind==="staticPanPreview")note(root,"нет PanDirection, движение выключено");
    }
    shader=true;blend=[2,0.5];
  }else id=await walk(root);
  if(fade)id=add("fade",[id],fade).id;
  if(shader)id=add("shader",[id]).id;
  if(blend)id=add("blend",[id],blend).id;
  add("output",[id,opacity]);
  const levels=[];
  for(const n of graph.nodes){
    const column=Math.max(0,...n.inputs.filter(Boolean).map(i=>graph.nodes[i-1].x/columnStep+1));
    n.x=column*columnStep;n.y=(levels[column]??0)*170;
    levels[column]=(levels[column]??0)+1;
  }
  graph.notes=[...notes];
  lower(graph);
  return graph;
}
