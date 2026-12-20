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
    const threshold=()=>{
      const ref=read("AlphaRef");
      if(Number.isInteger(ref)&&ref>=0&&ref<=255)return ref/255;
      note(n,"нет AlphaRef, временный порог 0,5 для редактирования");
      return 0.5;
    };
    const link=k=>child(n,k);
    // Old snapshots mark the whole path through TexEnvMap as unsupported.
    if(n.ir?.status==="unsupported"&&n.kind!=="texture"){
      const keys=n.links.map(l=>l.property),tags=(n.ir.tags??[]).map(t=>t.name);
      if(keys.some(k=>!link(k))||new Set(keys).size!==keys.length||new Set(tags).size!==tags.length)
        throw Error("Повреждён вход материала "+n.path);
    }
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
    }else if(n.kind==="material"&&n.ir?.status&&!["linked","unsupported"].includes(n.ir.status)){
      throw Error("Проверьте исходные связи "+n.path+" · "+n.ir.status);
    }else switch(({"Engine.TexEnvMap":"environment","Engine.VertexColor":"vertex","Engine.Cubemap":"cube"})[n.classPath]??n.ir?.op){
      case "coordinates":{
        const channel=read("SourceChannel")??read("TexCoordSource")??0;
        if(read("TexCoordSource")!=null&&channel!==read("TexCoordSource"))throw Error("Конфликт UV");
        result=add("coordinates",[await walk(take("Material"))],[channel]).id;
        if(!channel&&read("SourceChannel")==null)note(n,"канал не задан, выбран UV0");
        break;
      }
      case "vertex":{
        result=add("vertex").id;
        note(n,"на образце показан градиент, на модели используется цвет вершин");
        break;
      }
      case "cube":{
        const ids=[];
        for(let i=0;i<6;i++){
          const face=take("Face"+i);
          if(face?.kind!=="texture")throw Error("Нет грани Cubemap "+i+" · проверьте импорт");
          ids.push(await walk(face));
        }
        result=add("cube",ids).id;
        note(n,"проверьте ориентацию граней ±X, ±Y, ±Z");
        if(n===root)result=add("environment",[result]).id;
        break;
      }
      case "environment":{
        const image=take("Material");
        if(image?.kind!=="texture"&&image?.classPath!=="Engine.Cubemap")throw Error("TexEnvMap требует плоскую текстуру");
        result=add("environment",[await walk(image)]).id;
        note(n,"сферическая проекция 2D, проверьте TexCoordSource и EnvMapType");
        break;
      }
      case "shader":{
        const diffuse=take("Diffuse");
        result=await walk(diffuse);shader=true;
        const spec=take("Specular"),weight=take("SpecularityMask");
        if(spec?.classPath==="Engine.TexEnvMap"||spec?.ir?.op==="environment"){
          const env=await walk(spec);
          const amount=weight?add("channel",[await walk(weight)],[3]):add("color",[],["#ffffff",1]);
          result=add("specular",[result,env,amount.id],[read("SpecularScale")??1]).id;
          note(n,"проверьте силу отражения и канал маски (A)");
        }else if(spec||weight)note(n,"Specular без TexEnvMap не перенесён");
        const mask=take("Opacity");
        if(mask&&mask!==diffuse)opacity=add("channel",[await walk(mask)],[3]).id;
        const output=tag(n,"OutputBlending")?.symbol;
        if(read("AlphaTest")===true||output==="OB_Masked"){
          const ref=threshold();
          if(!blend)blend=[1,ref];
          else if(blend[0]===2)blend=[4,ref];
        }else if(mask||output==="OB_Translucent")blend??=[2,0.5];
        else if(spec?.classPath==="Engine.TexEnvMap"&&read("OutputBlending")==null){
          // A shared diffuse alpha can be a specularity mask only.
          blend??=[0,0.5];
        }
        if(read("TwoSided")===false||read("TreatAsTwoSided")===false)note(n,"поверхность редактора двусторонняя");
        if(read("OutputBlending")!=null&&!["OB_Normal","OB_Masked"].includes(output))note(n,"OutputBlending · проверьте режим вручную");
        break;
      }
      case "blend":{
        const frame=read("FrameBufferBlending");
        const mode=({0:0,2:2,8:3})[frame];
        const test=read("AlphaTest")===true;
        if(mode==null&&(!test||frame!=null))note(n,"нет подтверждённого режима FinalBlend");
        if(test){
          if(mode===3)throw Error("Сложение FinalBlend с AlphaTest пока недоступно");
          blend??=[mode===2?4:1,threshold()];
        }else if(mode!=null)blend??=[mode,0.5];
        if(read("ZWrite")===false||read("ZTest")===false)note(n,"проверьте режим глубины");
        result=await walk(take("Material"));
        break;
      }
      case "pan":{
        const v=read("PanDirection"),rate=read("PanRate");
        const input=await walk(take("Material"));
        if(Number.isFinite(v?.[1])&&Number.isFinite(rate)&&Math.abs(rate)<=64){
          const a=v[1]*Math.PI/32768;
          result=add("pan",[input],[Math.cos(a)*rate,Math.sin(a)*rate]).id;
          note(n,"проекция Yaw на UV требует сверки");
        }else{
          result=add("pan",[input],[0,0]).id;
          note(n,"направление или скорость вне профиля, движение выключено");
        }
        break;
      }
      case "combine":{
        const rgb=["CO_Use_Color_From_Material1","CO_Use_Color_From_Material2","CO_Multiply","CO_Add","CO_Subtract",
          "CO_AlphaBlend_With_Mask","CO_Add_With_Mask_Modulation","CO_Use_Color_From_Mask"].indexOf(tag(n,"CombineOperation")?.symbol);
        const alpha=["AO_Use_Mask","AO_Multiply","AO_Add","AO_Use_Alpha_From_Material1","AO_Use_Alpha_From_Material2"].indexOf(tag(n,"AlphaOperation")?.symbol);
        if(rgb<0||alpha<0&&read("AlphaOperation")!=null)throw Error("Неизвестная операция Combiner");
        const a=await walk(take("Material1")),b=take("Material2"),mask=take("Mask");
        const gain=read("Modulate4X")?4:read("Modulate2X")?2:1;
        const invert=read("InvertMask")===true;
        if(rgb===2&&b?.ir?.op==="fade"&&!mask){
          const value=k=>tag(b,k)?.value;
          if(!value("Color1")||!value("Color2")||!value("FadePeriod"))throw Error("Не хватает параметров FadeColor");
          fade=[hex(value("Color1")),hex(value("Color2")),value("FadePeriod"),value("FadePhase")??0];
          note(b,"плавная смена RGB, фаза и альфа требуют сверки");
          const white=add("color",[],["#ffffff",1]);
          result=add("combiner",[a,white.id],[0,gain]).id;
        }else{
          const second=await walk(b),m=mask?await walk(mask):null;
          if(rgb===5&&mask?.classPath==="Engine.VertexColor"){
            if(gain!==1||alpha!==-1&&alpha!==3)throw Error("Особый режим VertexColor");
            result=add("vertexMix",[a,second,m],[+invert]).id;
          }else if(rgb===5&&m&&["pan","environment"].includes(graph.nodes[second-1].type)){
            if(invert||gain!==1||alpha!==-1&&alpha!==3)throw Error("Особый режим динамического Combiner");
            result=add("overlay",[a,second,add("channel",[m],[3]).id]).id;
          }else result=add("combine",[a,second,m],[rgb,alpha<0?3:alpha,gain,+invert]).id;
          if(rgb>=5)note(n,"проверьте направление смешивания и маску A");
          if(alpha<0)note(n,"нет AlphaOperation, для редактирования взята альфа A");
        }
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
  const {missingUV}=lower(graph);
  if(missingUV)graph.notes.push("В модели нужен "+missingUV.map(k=>"UV"+k).join(", ")+". В текущем формате доступен UV0.");
  return graph;
}
