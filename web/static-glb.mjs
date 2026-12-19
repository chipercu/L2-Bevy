import {readCatalog,modelUrl} from "./asset-compiler.mjs";

// Narrow preview reader for the compiler's GLB profile. No external URIs,
// transforms or extensions. The original GLB stays usable in other tools.
export async function previewPacket(buffer,model,position){
  const check=ok=>{if(!ok)throw Error("GLB не соответствует каталогу или формату предпросмотра");};
  check(buffer.byteLength===model.bytes&&buffer.byteLength>=28&&buffer.byteLength<=16*1024*1024);
  const hash=new Uint8Array(await crypto.subtle.digest("SHA-256",buffer));
  check(Array.from(hash,v=>v.toString(16).padStart(2,"0")).join("")===model.digest);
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
  const bytes=new Uint8Array(20+word(bin-8)),header=new DataView(bytes.buffer);
  header.setUint32(0,n,true);header.setUint32(4,count,true);
  position.forEach((v,i)=>header.setFloat32(8+4*i,v,true));
  bytes.set(new Uint8Array(buffer,bin),20);
  const {min,max}=doc.accessors[0];
  const center=position.map((v,i)=>v+(min[i]+max[i])/2);
  const radius=Math.hypot(...max.map((v,i)=>v-min[i]))/2;
  return {bytes,center,radius};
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
    button.hidden=!row?.point||!model;
    button.disabled=false;
    button.textContent="Показать GLB 1:1";
    note.textContent=!row?.point||!target?"":model?
      model.triangles+" треугольников · исходная позиция без поворота и масштаба":
      "Для просмотра запустите экспорт во вкладке Asset Compiler.";
    button.onclick=async()=>{
      if(current){reset(row);return;}
      const {signal}=pending=new AbortController();
      button.disabled=true;
      try{
        const res=await fetch(modelUrl(model),{signal});
        if(!res.ok)throw Error("Файл GLB недоступен");
        const preview=await previewPacket(await res.arrayBuffer(),model,row.point);
        if(signal.aborted)return;
        if(globalThis.l2EditorCommands.length>5)throw Error("Очередь занята");
        globalThis.l2StaticPreview=preview.bytes;
        current=model;
        queue("static-preview:show");
        queue("static-focus:"+[...preview.center,preview.radius].join(","));
        button.textContent="Скрыть GLB";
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
