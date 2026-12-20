import {fresh,make,lower,limit,plan} from "./material-model.mjs";

export const columnStep=272;

// Copy supported links into an independent document. Never mutate the registry.
export async function importGraph(root,registry,load,source,edits,{repair=false,ancestors=new Set()}={}){
  if(ancestors.has(root.id)||ancestors.size>1)throw Error("MaterialSequence · цикл или вложенный шаг");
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
  let blend=null,opacity=null,shader=false;
  function pivot(image,read){
    const seen=new Set();
    while(image&&!seen.has(image.id)&&image.kind!=="texture"){
      seen.add(image.id);
      image=child(image,({"Engine.Cubemap":"Face0","Engine.Shader":"Diffuse","Engine.Combiner":"Material1"})[image.classPath]??"Material");
    }
    return ["U","V"].map((k,i)=>{
      const size=image?.surface?.[i?"height":"width"]??(image&&tag(image,k+"Size")?.value);
      const pixels=read(k+"Offset");
      if(pixels&&!size)throw Error("Для оси "+k+" нужны размеры текстуры");
      return pixels==null?0.5:pixels/(size||1);
    });
  }
  let shaderValues,emission,envOpacity;
  // An edited Content document is a snapshot. Keep parent UV transforms and
  // blend precedence, and remap only nodes reachable from the saved output.
  function inline(entry,n){
    const ids=new Map(),active=plan(entry.graph),out=active.at(-1);
    const mapped=i=>i==null?null:ids.get(i);
    let color=out.inputs[0];
    const outer=new Map(active.map(x=>[x.id,x]));
    while(["blend","shader","emissive"].includes(outer.get(color)?.type)){
      const node=outer.get(color);
      if(node.type==="blend")blend??=[...node.values];
      if(node.type==="shader"){shader=true;shaderValues=[...node.values];}
      if(node.type==="emissive")emission=[...node.values];
      color=node.inputs[0];
    }
    for(const node of active){
      if(node===out||["blend","shader","emissive"].includes(node.type))continue;
      const copy=add(node.type,node.inputs.map(mapped),[...node.values]);
      if(node.image)copy.image=node.image;
      if(node.frames)copy.frames=[...node.frames];
      if(node.label)copy.label=node.label;
      if(node.ramp)copy.ramp=node.ramp;
      ids.set(node.id,copy.id);
    }
    if(out.inputs[1]!=null){
      if(opacity)throw Error("Конфликт вложенных масок");
      opacity=mapped(out.inputs[1]);
    }
    note(n,"использована правка Content");
    (graph.applied??=[]).push(n.id);
    return mapped(color);
  }
  async function walk(n){
    if(!n)throw Error("Не найден вход материала");
    if(visiting.has(n.id)||visiting.size>=limit)throw Error("Проверьте циклы и глубину графа");
    if(cache.has(n.id))return cache.get(n.id);
    const entry=edits?.get(n.id);
    if(n!==root&&entry?.source?.id===n.id&&entry.source.hash===n.packageHash&&entry.source.ref===n.ref){
      const id=inline(entry,n);cache.set(n.id,id);return id;
    }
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
    const partial=repair&&["input","unresolved"].includes(n.ir?.status)&&
      ["shader","combine","environment"].includes(n.ir.op);
    const emissiveOnly=n.ir?.status==="input"&&n.ir.op==="shader"&&!link("Diffuse")&&link("SelfIllumination")?.kind==="texture";
    if(partial&&n.ir.status==="unresolved")for(const item of n.links){
      if(!link(item.property))note(n,"нет связи "+item.property+" · "+(item.path??item.status));
    }
    if(n.kind==="texture"){
      const sample=await load(n);
      const t=add(sample.frames?"animated":"texture");
      t.label=n.path;
      if(sample.frames){t.frames=sample.frames;t.values.splice(5,3,sample.fps,+sample.loop,sample.loopStart+1);}
      else t.image=sample.image;
      result=t.id;
    }else if(repair&&n.ir?.status==="input"&&n.ir.op==="blend"&&!link("Material")){
      result=add("blend",[null]).id;
      note(n,"в источнике нет Material. Подключите цвет вручную и проверьте режим смешивания");
    }else if(n.kind==="material"&&!partial&&!emissiveOnly&&n.ir?.status&&!["linked","unsupported"].includes(n.ir.status)){
      throw Error("Проверьте исходные связи "+n.path+" · "+n.ir.status);
    }else switch(({"Fire.FireTexture":"fire","Fire.WetTexture":"wet","Engine.TexPannerTriggered":"pan","Engine.TexOscillatorTriggered":"oscillate","Engine.UserDefinableMaterial":"user","Engine.TexEnvMap":"environment","Engine.VertexColor":"vertex","Engine.Cubemap":"cube","Engine.GlowModifier":"glow","Engine.MaterialSequence":"sequence"})[n.classPath]??n.ir?.op){
      case "fire":{
        const fx=n.procedural;
        if(!fx?.ramp)throw Error("FireTexture · импортируйте палитру из пакета");
        const {RenderHeat,FX_Heat,FX_Area,FX_Frequency,FX_Phase}=fx.params;
        const fire=add("fire",[],[(RenderHeat??FX_Heat??230)/255,(FX_Area??64)/255,(FX_Frequency??51)/255,(FX_Phase??0)/255]);
        fire.ramp=fx.ramp;
        graph.size=256;result=fire.id;
        note(n,"приближённое движение огня, 16 кадров. Палитра взята из пакета, симуляция искр отличается");
        break;
      }
      case "wet":{
        const image=take("SourceTexture");
        if(!image)throw Error("WetTexture · нет исходной карты воды");
        result=add("oscillate",[await walk(image)],[0.32,0.48,0.006,0.009,0,0.25]).id;
        note(n,"исходная карта воды с небольшим сдвигом UV для просмотра. Капли не моделируются");
        break;
      }
      case "user":{
        const background=await walk(take("BackGroundTexture"));
        const test=take("OnlyTestTexture"),fallback=take("FallbackMaterial");
        result=add("userTexture",[background,test?await walk(test):null,fallback?await walk(fallback):null]).id;
        note(n,"показан фон, тестовую или запасную текстуру можно выбрать в узле. Подстановка эмблемы сервером не выполняется");
        break;
      }
      case "sequence":{
        if(!n.links.length)throw Error("MaterialSequence · проверьте импорт атрибутов и ссылки шагов");
        if(read("Paused")||n.links.every(step=>step.seconds===0)){
          const steps=[];
          // Preserve the blend and alpha of each step separately.
          for(const [i] of n.links.entries()){
            const item=take("Step"+i);
            if(!item||visiting.has(item.id)||n!==root)throw Error("MaterialSequence · вложенный ручной шаг");
            const graphStep=await importGraph(item,registry,load,undefined,edits,{ancestors:new Set([...ancestors,n.id])});
            const ids=new Map(),remap=id=>id==null?null:ids.get(id);
            for(const node of plan(graphStep)){
              if(node.type==="output"){
                const color=remap(node.inputs[0]),alpha=remap(node.inputs[1]);
                if(alpha)throw Error("MaterialSequence · отдельная альфа шага");
                steps.push(color);
              }else{
                const copy=add(node.type,node.inputs.map(remap),[...node.values]);
                Object.assign(copy,Object.fromEntries(["image","label","frames","ramp"].filter(k=>node[k]!=null).map(k=>[k,node[k]])));
                ids.set(node.id,copy.id);
              }
            }
            graphStep.notes.forEach(s=>notes.add(s));
          }
          result=add("step",steps).id;
          note(n,"нет автоматического запуска, выберите шаг в узле. События игрового мира не подключены");
          break;
        }
        const sequence=make("sequence",1,0,0);
        sequence.values[0]=+(read("Loop")!==false);
        for(const [i,step] of n.links.entries()){
          sequence.inputs[i]=await walk(take("Step"+i));
          sequence.values.splice(1+i*2,2,step.seconds,step.action);
        }
        graph.size=256;
        result=add("sequence",sequence.inputs,sequence.values).id;
        note(n,"переходы запечены в кадры, игровые триггеры не воспроизводятся");
        break;
      }
      case "constant":
      case "color":{
        const modifier=n.ir.op==="color";
        const rgba=read("Color")??(modifier?[255,255,255,255]:[0,0,0,0]);
        const color=add("color",[],[hex(rgba),rgba[3]/255]);
        result=modifier?add("multiply",[await walk(take("Material")),color.id]).id:color.id;
        if(modifier&&read("AlphaBlend")!==false&&rgba[3]<255)blend??=[2,0.5];
        break;
      }
      case "opacity":{
        result=await walk(take("Material"));
        const mask=take("Opacity");
        if(mask){
          opacity=add("channel",[await walk(mask)],[3]).id;
          blend??=[2,0.5];
        }else note(n,"нет отдельной карты прозрачности");
        break;
      }
      case "glow":{
        if(repair&&!link("Material")){
          result=add("emissive",[null]).id;
          note(n,"нет входа GlowModifier, подключите карту свечения");break;
        }
        const input=await walk(take("Material")),rgba=read("GlowColor");
        if(!rgba){result=input;note(n,"GlowColor отсутствует. Сохранён вход без дополнительного свечения");break;}
        const tint=add("color",[],[hex(rgba),1]);
        result=add("add",[input,add("multiply",[input,tint.id]).id]).id;
        note(n,"приближение GlowColor через добавочный цвет, без ореола");
        break;
      }
      case "fade":{
        const a=read("Color1")??[0,0,0,0],b=read("Color2")??[0,0,0,0];
        const period=read("FadePeriod");
        if(!(period>0))throw Error("FadeColor · не задан период");
        const curve=read("ColorFadeType")===0?"fadeLinear":"fade";
        result=add(curve,[add("color",[],["#ffffff",1]).id],
          [hex(a),hex(b),period,(read("FadePhase")??0)%1]).id;
        if(read("ColorFadeType")==null)note(n,"тип кривой не задан, в редакторе используется плавный переход");
        note(n,"плавная смена RGB, проверьте фазу, кривую и альфа-канал");
        break;
      }
      case "scale":{
        const image=take("Material"),input=await walk(image);
        const axes=["U","V"],scale=axes.map(k=>1/(read(k+"Scale")??1));
        const offset=axes.map((k,i)=>{
          const pixels=read(k+"Offset")??0;
          const size=image.surface?.[i?"height":"width"];
          if(pixels&&!size)throw Error("TexScaler · нужны размеры изображения");
          return (1-scale[i])*-0.5-pixels*scale[i]/(size||1);
        });
        result=add("scale",[input],[...scale,...offset]).id;
        if(offset.some(Boolean))note(n,"проверьте начало отсчёта и смещение UV");
        break;
      }
      case "rotate":{
        const image=take("Material"),input=await walk(image),rotation=read("Rotation")??[0,0,0];
        const mode=read("TexRotationType")??0;
        const tex=graph.nodes[input-1];
        if(mode===0&&!rotation[0]&&!rotation[2]&&["texture","animated"].includes(tex.type)){
          const copy=add(tex.type,[],[...tex.values]);
          const a=rotation[1]%65536*2*Math.PI/65536;
          const [x,y]=pivot(image,read).map(v=>v-0.5);
          copy.values.splice(2,3,x*(1-Math.cos(a))+y*Math.sin(a),y*(1-Math.cos(a))-x*Math.sin(a),a*180/Math.PI);
          if(tex.frames)copy.frames=[...tex.frames];else copy.image=tex.image;
          copy.label=tex.label;result=copy.id;
        }else if(mode===1&&!rotation[0]&&!rotation[2]&&read("UOffset")==null&&read("VOffset")==null&&graph.nodes[input-1].type!=="environment"){
          result=add("rotate",[input],[rotation[1]/65536]).id;
        }else{
          const angle=i=>rotation[i]/65536;
          const yaw=k=>(read("Oscillation"+k)?.[1]??0)/65536;
          result=add("spin",[input],[mode,angle(1),angle(0),angle(2),yaw("Rate"),yaw("Amplitude"),yaw("Phase"),...pivot(image,read)]).id;
        }
        note(n,"проверьте центр и направление. На плоской карте используется Yaw, для отражений учитываются Pitch и Roll. Колебания по Yaw");
        break;
      }
      case "oscillate":{
        const axes=["U","V"],image=take("Material"),input=await walk(image);
        const triggered=n.classPath==="Engine.TexOscillatorTriggered";
        const defaults={Rate:[0,0.5],Phase:[0,0.25],Amplitude:[0,0.5]};
        const pair=(field,d)=>axes.map((k,i)=>read(k+"Oscillation"+field)??(triggered?defaults[field]?.[i]??d:d));
        const modes=pair("Type",0),values=[...pair("Rate",1),...pair("Amplitude",0.1),...pair("Phase",0)];
        if(modes.some(Boolean)){
          result=add("wave",[input],[...modes,...values,...pivot(image,read)]).id;
          note(n,"проверьте центр и фазу растяжения. Дрожание воспроизводится детерминированно");
        }else result=add("oscillate",[input],values).id;
        break;
      }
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
          if(!face&&repair){ids.push(null);note(n,"подключите грань "+i+" вручную");continue;}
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
        if(!image&&repair){
          result=add("environment",[null]).id;
          note(n,"нет карты отражения. Подключите текстуру к TexEnvMap");break;
        }
        if(image?.kind!=="texture"&&!["Engine.Cubemap","Engine.TexEnvMap","Engine.ColorModifier","Engine.TexScaler","Engine.TexPanner","Engine.TexRotator","Engine.TexOscillator","Engine.Combiner","Engine.MaterialSequence"].includes(image?.classPath))
          throw Error("TexEnvMap требует плоскую текстуру или карту окружения");
        const input=await walk(image);
        if(graph.nodes[input-1].type==="environment"){
          result=input;note(n,"вложенные проекции отражения используют одно направление");
        }else result=add("environment",[input]).id;
        note(n,"сферическая проекция 2D, проверьте TexCoordSource и EnvMapType");
        break;
      }
      case "shader":{
        let diffuse=take("Diffuse");
        if(!diffuse&&link("SelfIllumination")?.kind==="texture"){
          diffuse=take("SelfIllumination");emission=[1];
          note(n,"нет Diffuse, используется карта самосвечения. Проверьте яркость");
        }
        if(!diffuse&&repair){
          result=add("shader",[null]).id;
          note(n,"нет входа Diffuse. Подключите цвет к Shader");
        }else {result=await walk(diffuse);shader=true;}
        const spec=take("Specular"),weight=take("SpecularityMask");
        const map=spec&&child(spec,"Material");
        if(spec?.ir?.status==="unsupported"&&spec?.classPath==="Engine.TexEnvMap"&&tag(spec,"TexCoordSource")&&(!map&&!spec.links.length||map?.classPath==="Engine.Cubemap"&&!map.links.length)){
          note(n,"нет карты отражения "+spec.path+" · сохранены цвет и прозрачность");
        }else if(spec?.classPath==="Engine.TexEnvMap"||spec?.ir?.op==="environment"){
          const env=await walk(spec);
          const amount=weight?add("channel",[await walk(weight)],[3]):add("color",[],["#ffffff",1]);
          result=add("specular",[result,env,amount.id],[read("SpecularScale")??1]).id;
          note(n,"проверьте силу отражения и канал маски (A)");
        }else if(spec||weight)note(n,"Specular без TexEnvMap не перенесён");
        const mask=take("Opacity");
        if(mask?.classPath==="Engine.TexEnvMap"){
          if(envOpacity||opacity)throw Error("Конфликт проекций прозрачности");
          envOpacity=await walk(mask);
        }else if(mask&&mask!==diffuse)opacity=add("channel",[await walk(mask)],[3]).id;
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
        const unknownAlpha=alpha<0&&read("AlphaOperation")!=null;
        const unknown=rgb<0||unknownAlpha;
        if(unknown&&!repair)throw Error("Неизвестная операция Combiner");
        const firstInput=take("Material1"),b=take("Material2"),mask=take("Mask");
        if(repair&&(unknown||!firstInput||!b)){
          const inputs=[];
          for(const item of [firstInput,b,mask])inputs.push(item?await walk(item):null);
          result=add("combine",inputs,[rgb<0?8:rgb,unknownAlpha?5:alpha<0?3:alpha,read("Modulate4X")?4:read("Modulate2X")?2:1,+(read("InvertMask")===true)]).id;
          note(n,unknown?"уточните операцию в узле Combiner":"вход Combiner отсутствует в источнике, подключите карту вручную");break;
        }
        const a=await walk(firstInput);
        const gain=read("Modulate4X")?4:read("Modulate2X")?2:1;
        const invert=read("InvertMask")===true;
        if(rgb===2&&b&&!mask&&(b.ir?.op==="fade"||["fade","fadeLinear"].includes(graph.nodes[a-1].type))&&(alpha<0||alpha===3&&b.ir.op==="fade")){
          const second=await walk(b),first=b.ir.op==="fade"?a:second;
          const tint=graph.nodes[(first===a?second:a)-1];
          const base=gain===1?first:add("combiner",[first,add("color",[],["#ffffff",1]).id],[0,gain]).id;
          result=add(tint.type,[base],[...tint.values]).id;
          note(n,"для умножения оставлена альфа изображения");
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
    if(["Engine.TexPannerTriggered","Engine.TexOscillatorTriggered"].includes(n.classPath)){
      result=add("trigger",[await walk(link("Material")),result]).id;
      note(n,"ручной запуск движения. StopAfterPeriod "+(read("StopAfterPeriod")??0.5)+" с, повтор и остановка от акторов пока не подключены");
    }
    for(const l of n.links)if(!used.has(l.property))note(n,"пропущен вход "+l.property);
    visiting.delete(n.id);cache.set(n.id,result);
    return result;
  }
  let id;
  if(source?.program&&!edits?.size){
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
  if(envOpacity)id=add("envOpacity",[id,envOpacity]).id;
  if(shader)id=add("shader",[id],shaderValues).id;
  if(emission)id=add("emissive",[id],emission).id;
  if(blend)id=add("blend",[id],blend).id;
  add("output",[id,opacity]);
  const levels=[];
  for(const n of graph.nodes){
    const column=Math.max(0,...n.inputs.filter(Boolean).map(i=>graph.nodes[i-1].x/columnStep+1));
    n.x=column*columnStep;n.y=levels[column]??0;
    levels[column]=n.y+Math.max(170,90+28*n.values.length+20*n.inputs.length);
  }
  graph.notes=[...notes];
  let compiled;
  try{compiled=lower(graph);}
  catch(error){
    if(!repair)throw error;
    graph.notes.unshift("Для исходного графа требуется правка · "+error.message);
    return graph;
  }
  const {uvChannel,secondaryUV,maskUV,missingUV}=compiled;
  if(compiled.sampled){
    graph.size=256;
    graph.notes.push("Вложенное движение UV запекается в цикл из "+compiled.sampled.count+" кадров");
  }
  if(maskUV!=null)graph.notes.push("Маска использует отдельный канал UV"+maskUV+".");
  if(missingUV)graph.notes.push("Для этих слоёв разные UV пока доступны только для редактирования.");
  if(secondaryUV!=null)graph.notes.push("Второй слой использует UV"+secondaryUV+". Образец показывает общую развёртку.");
  if(uvChannel)graph.notes.push("Секция требует UV"+uvChannel+". Проверьте каналы модели перед назначением.");
  return graph;
}
