import {readCatalog,modelUrl} from "./asset-compiler.mjs";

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
  check(doc.asset.generator==="L2-Bevy Static Mesh 1"&&doc.meshes.length===1&&
    doc.buffers.length===1&&!doc.buffers[0].uri&&doc.buffers[0].byteLength===word(bin-8)&&
    word(bin-8)===n*32+Math.ceil(count/2)*4&&doc.bufferViews.length===4);
  const mesh=doc.meshes[0],source=mesh.extras.source;
  check(source.packageHash===model.packageHash&&source.ref===model.ref&&source.path===model.path);
  doc.bufferViews.forEach((v,i)=>check(v.buffer===0&&v.byteOffset===[0,n*12,n*24,n*32][i]&&
    v.byteLength===[n*12,n*12,n*8,count*2][i]));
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
    buffer.byteLength===bin+32*n+Math.ceil(count/2)*4);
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
  return model.game.surfaces?attachSurfaces(preview,view,slots,model.game.surfaces,fetcher,check):preview;
}

// Only populated L2M1 slots produce draw ranges. Resolve by slot and AssetId,
// never by the order or name of the material files.
async function attachSurfaces(preview,view,slots,surfaces,fetcher,check){
  const bindings=new Map(surfaces.map(s=>[s.slot,s]));
  check(bindings.size===surfaces.length&&bindings.size>0&&bindings.size<=slots);
  const base=preview.bytes.length;
  const data=new Uint8Array(base+4+44*bindings.size);
  data.set(preview.bytes);
  data.set([83,85,82,49],base);
  const out=new DataView(data.buffer);
  const descriptors=new Map();
  let offset=base+4;
  for(let i=0;i<slots;i++){
    const at=48+i*24,length=view.getUint32(at+8,true);
    if(!length)continue;
    const surface=bindings.get(i);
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
      check(d.schema===1&&d.type==="mask"&&d.doubleSided===true&&d.texture===surface.texture&&
        Number.isInteger(d.alphaRef)&&d.alphaRef>=0&&d.alphaRef<=255);
      mode=d.alphaRef+1;
    }else check(surface.id===surface.texture);
    out.setUint32(offset,view.getUint32(at+4,true),true);
    out.setUint32(offset+4,length,true);
    out.setUint32(offset+8,mode,true);
    data.set(surface.digest.match(/../g).map(v=>parseInt(v,16)),offset+12);
    offset+=44;
  }
  check(offset===data.length);
  return {...preview,bytes:data};
}

function packet(buffer,model,position,bin,min,max){
  const n=model.vertices,count=3*model.triangles;
  const bytes=new Uint8Array(20+buffer.byteLength-bin),header=new DataView(bytes.buffer);

  header.setUint32(0,n,true);header.setUint32(4,count,true);
  position.forEach((v,i)=>header.setFloat32(8+4*i,v,true));
  bytes.set(new Uint8Array(buffer,bin),20);
  const center=position.map((v,i)=>v+(min[i]+max[i])/2);
  const radius=Math.hypot(...max.map((v,i)=>v-min[i]))/2;
  return {bytes,center,radius};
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

export function mountPreview(panel,queue){
  const button=panel.querySelector("[data-glb]"),note=panel.querySelector("[data-glb-info]");
  let selected,models=[],current,pending;
  function reset(row){
    pending?.abort();
    if(current)queue("static-preview:hide");
    current=null;
    selected=row;
    const target=row?.found&&row.mesh.target;
    const model=target&&models.find(m=>m.packageHash===target.packageHash&&m.ref===target.ref);
    if(model)window.dispatchEvent(new CustomEvent("l2-glb-select",{detail:model.digest}));
    const issue=row?.actor&&placementIssue(row.actor);
    button.hidden=!row?.point||!model||!!issue;
    button.disabled=false;
    button.textContent=model?.game?"Показать модель 1:1":"Показать GLB 1:1";
    note.textContent=!row?.point||!target?"":issue?issue:model?
      model.triangles+" треугольников · "+(model.game?.surfaces?"Секции с текстурами · "+model.game.surfaces.length:"Без материала")+" · "+placementNote(row.actor):
      "Для просмотра запустите экспорт на вкладке «Импорт».";
    button.onclick=async()=>{
      if(issue)return;
      if(current){reset(row);return;}
      const {signal}=pending=new AbortController();
      button.disabled=true;
      try{
        const url=model.game?"./assets/meshes/"+model.game.digest+".l2m":modelUrl(model);
        const res=await fetch(url,{signal});
        if(!res.ok)throw Error("Файл модели недоступен");
        const preview=await (model.game?preparedPacket:previewPacket)(await res.arrayBuffer(),model,row.point,url=>fetch(url,{signal}));
        if(signal.aborted)return;
        if(globalThis.l2EditorCommands.length>5)throw Error("Очередь занята");
        globalThis.l2StaticPreview=preview.bytes;
        current=model;
        queue(placementCommand(row.actor));
        button.textContent="Скрыть модель";
      }catch(err){if(!signal.aborted)note.textContent=err.message;}
      finally{if(!signal.aborted)button.disabled=false;}
    };
  }
  async function refresh(){
    try{models=await readCatalog();}catch{models=[];}
    reset(selected);
  }
  window.addEventListener("l2-glb-update",refresh);
  window.addEventListener("l2-editor",({detail:{channel,value}})=>{
    if(channel==="static-preview"&&value!=="ok"){reset(selected);note.textContent=value;}
  });
  return {reset,refresh};
}
