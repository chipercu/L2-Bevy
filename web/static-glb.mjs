import {readCatalog,modelUrl,mappedSlots,materialSummary} from "./asset-compiler.mjs";

// Narrow preview reader for the compiler's GLB profile. No external URIs,
// transforms or extensions. The original GLB stays usable in other tools.
export function glbProfile(buffer,model){
  const check=ok=>{if(!ok)throw Error("GLB не соответствует каталогу или формату предпросмотра");};
  check(buffer.byteLength===model.bytes&&buffer.byteLength>=28&&buffer.byteLength<=16*1024*1024);
  const dv=new DataView(buffer),word=i=>dv.getUint32(i,true);
  check(word(0)===0x46546c67&&word(4)===2&&word(8)===buffer.byteLength&&word(16)===0x4e4f534a);
  const jsonSize=word(12),bin=28+jsonSize;
  check(bin%4===0&&bin<=buffer.byteLength&&word(bin-4)===0x004e4942&&word(bin-8)===buffer.byteLength-bin);
  const doc=JSON.parse(new TextDecoder().decode(new Uint8Array(buffer,20,jsonSize)));
  const n=model.vertices,count=model.triangles*3;
  const extra=(model.uvSets??1)-1,start=n*32+Math.ceil(count/2)*4;
  check(Number.isInteger(extra)&&extra>=0&&extra<=3);
  check(doc.asset.generator==="L2-Bevy Static Mesh 1"&&doc.meshes.length===1&&
    doc.buffers.length===1&&!doc.buffers[0].uri&&doc.buffers[0].byteLength===word(bin-8)&&
    word(bin-8)===start+extra*n*8&&doc.bufferViews.length===4+extra);
  const mesh=doc.meshes[0],source=mesh.extras.source;
  check(source.packageHash===model.packageHash&&source.ref===model.ref&&source.path===model.path);
  doc.bufferViews.slice(0,4).forEach((v,i)=>check(v.buffer===0&&v.byteOffset===[0,n*12,n*24,n*32][i]&&
    v.byteLength===[n*12,n*12,n*8,count*2][i]));
  for(let i=0;i<extra;i++){
    const v=doc.bufferViews[4+i],a=doc.accessors[3+i];
    check(v.buffer===0&&v.byteOffset===start+i*8*n&&v.byteLength===8*n&&
      a.bufferView===4+i&&a.count===n&&a.componentType===5126&&a.type==="VEC2"&&
      mesh.primitives.every(p=>p.attributes["TEXCOORD_"+(i+1)]===3+i));
  }
  for(let i=0;i<3;i++){
    const a=doc.accessors[i];
    check(a.bufferView===i&&a.count===n&&a.componentType===5126&&a.type===(i===2?"VEC2":"VEC3"));
  }
  let end=0;
  for(const p of mesh.primitives){
    const a=doc.accessors[p.indices];
    check(a.bufferView===3&&a.byteOffset===end*2&&a.componentType===5123&&a.type==="SCALAR"&&a.count%3===0&&
      p.attributes.POSITION===0&&p.attributes.NORMAL===1&&p.attributes.TEXCOORD_0===2);
    end+=a.count;
  }
  check(end===count);
  return {bin,mesh,doc};
}

async function checkDigest(buffer,digest){
  const hash=new Uint8Array(await crypto.subtle.digest("SHA-256",buffer));
  if(Array.from(hash,v=>v.toString(16).padStart(2,"0")).join("")!==digest)
    throw Error("Не совпадает SHA-256 модели");
}

export async function previewPacket(buffer,model,position){
  await checkDigest(buffer,model.digest);
  const {bin,doc}=glbProfile(buffer,model);
  const {min,max}=doc.accessors[0];
  return packet(buffer,model,position,bin,min,max);
}

export async function preparedPacket(buffer,model,position,fetcher=globalThis.fetch){
  const check=ok=>{if(!ok)throw Error("Повреждена сборка модели L2M1");};
  check(buffer.byteLength===model.game.bytes&&buffer.byteLength>=48&&buffer.byteLength<=16*1024*1024);
  await checkDigest(buffer,model.game.digest);
  const view=new DataView(buffer),word=i=>view.getUint32(i,true);
  const n=word(12),count=word(16),slots=word(20),bin=48+24*slots;
  check(word(0)===0x314d324c&&view.getBigUint64(4,true)===BigInt("0x"+model.assetId)&&
    n===model.vertices&&count===3*model.triangles&&slots>0&&slots<=1024&&
    Number.isInteger(model.uvSets??1)&&(model.uvSets??1)>=1&&(model.uvSets??1)<=4&&
    buffer.byteLength===bin+32*n+Math.ceil(count/2)*4+8*n*((model.uvSets??1)-1));
  let end=0;
  for(let i=0;i<slots;i++){
    const at=48+24*i,length=word(at+8);
    check(word(at)===i&&word(at+12)<=1&&length%3===0&&(!length||word(at+4)===end));
    end+=length;
  }
  check(end===count);
  const vector=at=>[0,4,8].map(i=>view.getFloat32(at+i,true));
  const min=vector(24),max=vector(36);
  check(min.every((v,i)=>Number.isFinite(v)&&Number.isFinite(max[i])&&v<=max[i]));
  const preview=packet(buffer,model,position,bin,min,max);
  if(!model.overrides&&!model.game.partial)return model.game.surfaces?attachSurfaces(preview,view,slots,model.game.surfaces,fetcher,check):preview;
  if(Object.values(model.overrides??{}).some(s=>[-4,-7,-10,-15,-16,-17].includes(s?.layers?.[0]))){
    const digest=model.game.colors;
    if(!/^[a-f0-9]{64}$/.test(digest))throw Error("Импортируйте цвет вершин для выбранной модели");
    const response=await fetcher("/asset-compiler/colors/"+digest);
    check(response.ok);
    const bgra=await response.arrayBuffer();
    check(bgra.byteLength===4*n);
    await checkDigest(bgra,digest);
    const offset=preview.bytes.length,packet=new Uint8Array(offset+4+bgra.byteLength);
    packet.set(preview.bytes);packet.set([86,67,48,49],offset);packet.set(new Uint8Array(bgra),offset+4);
    preview.bytes=packet;
  }
  const saved=new Map(model.game.surfaces?.map(s=>[s.slot,s]));
  const surfaces=[];
  for(let slot=0;slot<slots;slot++){
    if(!word(48+24*slot+8))continue;
    const local=model.overrides?.[slot];
    if(local?.sourceId)check(word(60+24*slot)===1&&view.getBigUint64(64+slot*24,true).toString(16).padStart(16,"0")===local.sourceId);
    if(local)check(/^[a-f0-9]{64}$/.test(local.digest)&&typeof local.alpha==="boolean");
    surfaces.push(local?{slot,local}:saved.get(slot)??{slot,empty:true});
  }
  const channels=surfaces.map(({local})=>{
    const a=local?.uvChannel??0,b=local?.secondaryUV,m=local?.maskUV;
    for(const k of [a,b,m])if(k!=null&&(!Number.isInteger(k)||k<0||k>=(model.uvSets??1)))throw Error("В модели нет UV"+k);
    check((b!=null)===[-8,-9,-10,-17,-18,-22].includes(local?.layers?.[0])&&(a!==b||m!=null));
    check((m!=null)===(local?.layers?.[0]===-9&&local.layers[3]===2));
    return a+4*(b??0)+16*(m??0);
  });
  const used=[...new Set(channels.flatMap(c=>[c&3,(c>>2)&3,c>>4]))].filter(k=>k!==0).sort();
  if(used.length){
    const at=preview.bytes.length;
    const data=new Uint8Array(at+6+channels.length+used.length*8*n);
    data.set(preview.bytes);
    data.set([85,86,48,49,channels.length&255,channels.length>>8,...channels],at);
    for(const [i,k] of used.entries()){
      const from=bin+32*n+Math.ceil(count/2)*4+(k-1)*8*n;
      data.set(new Uint8Array(buffer,from,n*8),at+6+channels.length+i*8*n);
    }
    preview.bytes=data;
  }
  return attachSurfaces(preview,view,slots,surfaces,fetcher,check,true);
}

// Only populated L2M1 slots produce draw ranges. Resolve by slot and AssetId,
// never by the order or name of the material files.
async function attachSurfaces(preview,view,slots,surfaces,fetcher,check,custom=false){
  const bindings=new Map(surfaces.map(s=>[s.slot,s]));
  check(bindings.size===surfaces.length&&bindings.size>0&&bindings.size<=slots);
  const base=preview.bytes.length;
  const stride=surfaces.some(s=>s.animation||s.local?.animation||s.local?.layers)?204:surfaces.some(s=>s.local?.profile||s.mode==="glow")?188:44;
  const data=new Uint8Array(base+4+stride*bindings.size);
  data.set(preview.bytes);
  data.set([83,85,82,stride===44?49:stride===188?50:51],base);
  const out=new DataView(data.buffer);
  const descriptors=new Map();
  let offset=base+4;
  for(let i=0;i<slots;i++){
    const at=48+i*24,length=view.getUint32(at+8,true);
    if(!length)continue;
    const surface=bindings.get(i);
    if(surface?.preview==="unassigned"){
      check(surface.empty===true&&!surface.local&&!surface.digest&&
        view.getUint32(at+12,true)===0&&view.getBigUint64(at+16,true)===0n);
    }
    if((custom&&(surface?.local||surface?.empty))||surface?.preview==="unassigned"){
      out.setUint32(offset,view.getUint32(at+4,true),true);
      out.setUint32(offset+4,length,true);
      out.setUint32(offset+8,surface.empty?65535:surface.local.alpha?257:0,true);
      if(surface.local)data.set(surface.local.digest.match(/../g).map(v=>parseInt(v,16)),offset+12);
      const fx=surface.local?.profile;
      if(fx){
        check(fx.length===28&&fx.every(Number.isFinite));
        fx.forEach((v,i)=>out.setFloat32(offset+44+i*4,v,true));
        const clip=surface.local?.animation;
        if(surface.local.layers){
          check(surface.local.layers.length===4&&surface.local.layers.every(Number.isFinite));
          surface.local.layers.forEach((v,i)=>out.setFloat32(offset+188+4*i,v,true));
        }else if(clip){
          out.setFloat32(offset+188,clip.fps,true);
          out.setFloat32(offset+192,clip.loopStart,true);
          out.setFloat32(offset+196,clip.count,true);
        }
        if(fx[23]>0){
          check(/^[a-f0-9]{64}$/.test(surface.local.normal));
          data.set(surface.local.normal.match(/../g).map(v=>parseInt(v,16)),offset+156);
        }
      }
      offset+=stride;
      continue;
    }
    check(surface&&view.getUint32(at+12,true)===1&&
      view.getBigUint64(at+16,true).toString(16).padStart(16,"0")===surface.id&&
      /^[0-9a-f]{64}$/.test(surface.digest));
    let mode=0;
    if(surface.material){
      check(/^[0-9a-f]{64}$/.test(surface.material));
      if(!descriptors.has(surface.material)){
        const res=await fetcher("./assets/materials/"+surface.material+".json");
        if(!res.ok)throw Error("Материал недоступен. Пересоберите модели.");
        const buffer=await res.arrayBuffer();
        check(buffer.byteLength<=4096);
        await checkDigest(buffer,surface.material);
        descriptors.set(surface.material,JSON.parse(new TextDecoder().decode(buffer)));
      }
      const d=descriptors.get(surface.material);
      check(d.schema===1&&d.texture===surface.texture);
      if(d.type==="mask"){
        check(!surface.preview&&d.doubleSided===true&&Number.isInteger(d.alphaRef)&&d.alphaRef>=0&&d.alphaRef<=255);
        mode=d.alphaRef+1;
      }else if(d.type==="layerPreview"){
        check(surface.preview===d.type&&surface.mode===d.mode&&["opaque","blend","cutout","glow"].includes(d.mode));
        mode={opaque:0,blend:257,cutout:129,glow:258}[d.mode];
        if(d.mode==="glow"){
          const fade=d.fade??[1,1,1,0,1,1,1,0];
          check(Array.isArray(fade)&&fade.length===8&&fade.every((x,j)=>Number.isFinite(x)&&
            (j===7?Math.abs(x)<=64:x>=0&&x<=(j===3?50:1))));
          // Use the shared SUR2 emissive pass. RGB tint only, never infer a missing alpha operation.
          const fx=[0,0,0,0, 1,1,0,0, 0,0,0,0,...fade, 1,0,d.fade?2:1,0, 0,0,3,0.5];
          fx.forEach((v,j)=>out.setFloat32(offset+44+4*j,v,true));
        }else check(d.fade===undefined);
      }else if(d.type==="finalBlend"){
        check(surface.preview===d.type&&Number.isInteger(d.frame)&&typeof d.mode==="string"&&
          ({0:"opaque",2:"alpha",8:"add"})[d.frame]===d.mode&&(d.twoSided===null||typeof d.twoSided==="boolean"));
        mode=d.frame===8?258:d.frame===2?257:0;
      }else{
        check(surface.preview===d.type&&["diffusePreview","litDiffusePreview","opacityPreview"].includes(d.type)&&
          (d.outputBlending===null||d.outputBlending===1)&&(d.twoSided===null||typeof d.twoSided==="boolean"));
        mode=d.outputBlending===1?129:d.type==="opacityPreview"?257:0;
      }
    }else{
      check(surface.id===surface.texture&&[undefined,"textureRgb","textureAlpha","textureCutout"].includes(surface.preview));
      if(surface.preview==="textureAlpha")mode=257;
      if(surface.preview==="textureCutout"){
        const ref=surface.alphaRef;
        check(ref===null||Number.isInteger(ref)&&ref>=0&&ref<=255);
        mode=1+(ref??128);
      }
    }
    out.setUint32(offset,view.getUint32(at+4,true),true);
    out.setUint32(offset+4,length,true);
    out.setUint32(offset+8,mode,true);
    if(surface.animation){
      const {fps,count,loopStart}=surface.animation;
      if(surface.mode!=="glow"){
        const blend=mode===258?3:mode===257?2:mode?1:0;
        const fx=[0,0,0,0,1,1,0,0,0,0,0,0,1,1,1,0,1,1,1,0,0.8,0,0,0,0,0,blend,blend===1?(mode-1)/255:0.5];
        fx.forEach((v,j)=>out.setFloat32(offset+44+4*j,v,true));
      }
      out.setFloat32(offset+188,fps,true);out.setFloat32(offset+192,loopStart,true);out.setFloat32(offset+196,count,true);
    }
    data.set(surface.digest.match(/../g).map(v=>parseInt(v,16)),offset+12);
    offset+=stride;
  }
  check(offset===data.length);
  return {...preview,bytes:data};
}

function packet(buffer,model,position,bin,min,max){
  const n=model.vertices,count=3*model.triangles;
  const billboard=(model.game??model).billboard===true;
  const length=32*n+Math.ceil(count/2)*4;
  const bytes=new Uint8Array(20+length+(billboard?4:0)),header=new DataView(bytes.buffer);

  header.setUint32(0,n,true);header.setUint32(4,count,true);
  position.forEach((v,i)=>header.setFloat32(8+4*i,v,true));
  bytes.set(new Uint8Array(buffer,bin,length),20);
  // Optional BB01 precedes vertex colors and section records in preview and release.
  if(billboard)bytes.set([66,66,48,49],bytes.length-4);
  const center=position.map((v,i)=>v+(min[i]+max[i])/2);
  const dimensions=max.map((v,i)=>v-min[i]);
  return {bytes,center,dimensions,radius:Math.hypot(...dimensions)/2};
}

// Empty fields preserve absent tags. The Rust preview applies the defaults.
export function placementCommand({rotation,drawScale,drawScale3D,prePivot}){
  return ["static-preview:show",rotation?.join(","),drawScale,drawScale3D?.join(","),prePivot?.join(",")].join("|");
}

export function placementIssue({drawScale,drawScale3D,prePivot}){
  if(prePivot?.some(v=>v!==0))return "Ненулевой PrePivot ещё не проверен";
  if(drawScale===0||drawScale3D?.includes(0))return "В карте записан нулевой масштаб. Доступна только метка.";
}

function placementNote({rotation,drawScale,drawScale3D}){
  const [pitch,yaw,roll]=(rotation??[0,0,0]).map(v=>((v<<16>>16)*360/65536).toFixed(2)+"°");
  const scale=(drawScale3D??[1,1,1]).map(v=>v*(drawScale??1));
  return "Предпросмотр · Pitch "+pitch+" · Yaw "+yaw+" · Roll "+roll+
    " · Масштаб UE XYZ "+scale.map(v=>Number(v.toPrecision(5))).join(" / ")+
    (scale[0]*scale[1]*scale[2]<0?" · отражение":"");
}

const matchModel=(models,row)=>{
  const target=row?.found&&row.mesh?.target;
  return target&&models.find(m=>m.packageHash===target.packageHash&&m.ref===target.ref);
};

// Use the full active region, independent of the text and package filters.
// Keep the selection first even when several origins coincide.
export function nearbyModels(anchor,rows,models,radius){
  if(!anchor?.point||![3,10,25].includes(radius))throw Error("Проверьте точку и радиус");
  const candidates=[];
  for(const row of rows){
    if(!row.point||row.actor.levelIndex===null)continue;
    const distance=Math.hypot(...row.point.map((v,i)=>v-anchor.point[i]));
    if(distance<=radius)candidates.push({row,distance:row===anchor?-1:distance});
  }
  candidates.sort((a,b)=>a.distance-b.distance||a.row.actor.ref-b.row.actor.ref);
  const groups=new Map();
  let count=0,missing=0,invalid=0,limited=0,bytes=0,gray=0;
  for(const {row} of candidates){
    if(placementIssue(row.actor)){invalid++;continue;}
    const model=matchModel(models,row);
    if(!model?.game){missing++;continue;}
    const key=model.assetId;
    const extra=groups.has(key)?0:model.game.bytes;
    if(count>=32||bytes+extra>16*1024*1024){limited++;continue;}
    if(!groups.has(key))groups.set(key,{model,instances:[]});
    groups.get(key).instances.push(row);
    if(!mappedSlots(model))gray++;
    count++;
    bytes+=extra;
  }
  return {groups:[...groups.values()],count,missing,invalid,limited,gray};
}

export async function loadPreview(model,point,fetcher){
  const url=model.game?"./assets/meshes/"+model.game.digest+".l2m":modelUrl(model);
  const res=await fetcher(url);
  if(!res.ok)throw Error("Файл модели недоступен");
  return (model.game?preparedPacket:previewPacket)(await res.arrayBuffer(),model,point,fetcher);
}

export async function groupPreview(plan,fetcher){
  const lines=["static-preview:group"],packets=[];
  let size=0;
  for(const {model,instances} of plan.groups){
    const {bytes}=await loadPreview(model,[0,0,0],fetcher);
    size+=bytes.length;
    if(size>16*1024*1024)throw Error("Группа больше 16 МиБ. Уменьшите радиус.");
    packets.push(bytes);
    for(const [index,{actor,point}] of instances.entries()){
      const fields=placementCommand(actor).slice("static-preview:".length);
      lines.push([index?0:bytes.length,point.join(","),fields].join(":"));
    }
  }
  const bytes=new Uint8Array(size);
  let offset=0;
  for(const packet of packets){
    bytes.set(packet,offset);
    offset+=packet.length;
  }
  return {bytes,command:lines.join("\n")};
}

function summary(plan){
  return ["В группе · "+plan.count,"Моделей · "+plan.groups.length,
    plan.gray&&"Без материалов · "+plan.gray,plan.missing&&"Нет сборки · "+plan.missing,
    plan.invalid&&"Без размещения · "+plan.invalid,plan.limited&&"Сверх лимита · "+plan.limited
  ].filter(Boolean).join(" / ");
}

export function mountPreview(panel,queue,regionRows){
  const get=selector=>panel.querySelector(selector);
  const button=get("[data-glb]"),note=get("[data-glb-info]");
  const group=get("[data-nearby]"),radius=get("[data-nearby-radius]"),stats=get("[data-nearby-info]");
  let selected,models=[],current,pending,refreshId=0;
  function reset(row){
    pending?.abort();
    if(current)queue("static-preview:hide");
    current=null;
    selected=row;
    const target=row?.found&&row.mesh?.target;
    const model=matchModel(models,row);
    if(model)window.dispatchEvent(new CustomEvent("material-mesh",{detail:model.assetId}));
    if(model)window.dispatchEvent(new CustomEvent("l2-glb-select",{detail:model.digest}));
    const issue=row?.actor&&placementIssue(row.actor);
    button.hidden=!row?.point||!model||!!issue;
    const singleText=model?.game?"Показать модель 1:1":"Показать GLB 1:1";
    const noteText=!row?.point?"":issue?issue:!target?"":model?
      model.triangles+" треугольников · "+materialSummary(model)+(model.game?.surfaces?
        (model.game.surfaces.some(s=>s.preview==="textureRgb")?" · RGB без подтверждённого режима альфа":"")+
        (model.game.surfaces.some(s=>s.empty)?" · Пустой исходный слот, можно назначить материал":"")+
        (model.game.surfaces.some(s=>s.preview==="textureCutout"&&s.alphaRef===null||s.mode==="cutout")?" · Порог маски 128/255 для просмотра":"")+
        (model.game.surfaces.some(s=>s.preview?.endsWith("Preview"))?" · Упрощённый шейдер":""):"")+" · "+placementNote(row.actor):
      "Для просмотра запустите экспорт на вкладке «Импорт».";
    const plan=row?.point?nearbyModels(row,regionRows(),models,Number(radius.value)):null;
    get("[data-nearby-tools]").hidden=!plan;
    stats.textContent=plan?summary(plan):"";
    function controls(busy){
      button.disabled=radius.disabled=busy;
      group.disabled=busy||!plan?.count;
      button.textContent=current==="single"?"Скрыть модель":singleText;
      group.textContent=current==="group"?"Скрыть группу":"Группа в радиусе";
    }
    note.textContent=noteText;
    controls(false);
    async function show(mode){
      if(current===mode){reset(row);return;}
      if(!plan||mode==="single"&&button.hidden||mode==="group"&&!plan.count)return;
      const {signal}=pending=new AbortController();
      const fetcher=url=>fetch(url,{signal});
      controls(true);
      note.textContent="Загрузка моделей…";
      try{
        const preview=mode==="group"?await groupPreview(plan,fetcher):await loadPreview(model,row.point,fetcher);
        if(signal.aborted)return;
        if(globalThis.l2EditorCommands.length>5||globalThis.l2StaticPreview)throw Error("Очередь занята");
        globalThis.l2StaticPreview=preview.bytes;
        current=mode;
        queue(preview.command??placementCommand(row.actor));
        note.textContent=noteText;
      }catch(err){if(!signal.aborted)note.textContent=err.message;}
      finally{if(!signal.aborted)controls(false);}
    }
    button.onclick=()=>show("single");
    group.onclick=()=>show("group");
    radius.onchange=()=>{
      const reopen=current==="group";
      reset(row);
      if(reopen&&!group.disabled)group.click();
    };
  }
  async function refresh(){
    const id=++refreshId;
    let catalog;
    try{catalog=await readCatalog();}catch{catalog=[];}
    if(id!==refreshId)return;
    models=catalog;
    reset(selected);
  }
  window.addEventListener("l2-glb-update",refresh);
  window.addEventListener("l2-editor",({detail:{channel,value}})=>{
    if(channel==="static-preview"&&value!=="ok"){reset(selected);note.textContent=value;}
  });
  return {reset,refresh};
}
