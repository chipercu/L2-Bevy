import {loadPreview} from "./static-glb.mjs";

// Every response carries its session and request number. Zero is reserved for
// snapshot replacement. A header without a body clears the layer or fails a job.
function packet(epoch,ticket,bytes=new Uint8Array()){
  const data=new Uint8Array(8+bytes.length);
  const view=new DataView(data.buffer);
  view.setUint32(0,epoch,true);
  view.setUint32(4,ticket,true);
  data.set(bytes,8);
  return data;
}

export function placementPacket(epoch,{regions,models}){
  const assets=new Set(models.map(m=>m.assetId));
  const rows=regions.flatMap(r=>r.chunks.flatMap(c=>c.instances.map(a=>[r,c,a])));
  const data=packet(epoch,0,new Uint8Array(76*rows.length));
  const view=new DataView(data.buffer);
  let at=8;
  for(const [region,{index,origin},a] of rows){
    if(!assets.has(a.assetId)||![a.instanceId,a.assetId].every(s=>/^[0-9a-f]{16}$/.test(s))||
       !/^\d\d_\d\d$/.test(region.id)||index.length!==2||origin.length!==3||
       a.position.length!==3||a.rotation.length!==4||a.scale.length!==3)throw Error("placement");
    for(const id of [a.instanceId,a.assetId]){
      view.setBigUint64(at,BigInt("0x"+id),true);
      at+=8;
    }
    for(const i of [...region.id.split("_").map(Number),...index]){
      if(!Number.isInteger(i)||i<0||i>65535)throw Error("index");
      view.setUint16(at,i,true);
      at+=2;
    }
    for(const f of [...origin,...a.position,...a.rotation,...a.scale]){
      if(!Number.isFinite(f))throw Error("transform");
      view.setFloat32(at,f,true);
      at+=4;
    }
  }
  return data;
}

export function mountWorld(panel,onSnapshot=()=>{}){
  const toggle=panel.querySelector("[data-mesh-world]");
  const note=panel.querySelector("[data-mesh-stats]");
  const pending=new Map();
  const packets=globalThis.l2WorldPackets=[];
  let epoch=0,models=new Map(),manifest;
  async function refresh(event){
    const session=++epoch;
    onSnapshot(null,session);
    manifest?.abort();
    for(const job of pending.values())job.abort();
    pending.clear();
    models.clear();
    packets.length=0;
    packets.push(packet(epoch,0));
    note.textContent=toggle.checked?"Загрузка размещений…":"Окружение отключено";
    if(!toggle.checked)return;
    manifest=new AbortController();
    try{
      const res=await fetch("/asset-compiler/placements.json",{cache:"no-store",signal:manifest.signal});
      if(!res.ok)throw Error("manifest");
      const snapshot=await res.json();
      if(session!==epoch)return;
      const draft=event?.detail?.draft;
      if(draft){
        const [,id,slot]=draft.target.split(":");
        const model=snapshot.models.find(m=>m.assetId===id);
        if(model)(model.overrides??={})[slot]=draft.binding;
      }
      onSnapshot(snapshot,epoch);
      const data=placementPacket(epoch,snapshot);
      models=new Map(snapshot.models.map(m=>[m.assetId,m]));
      packets.push(data);
    }catch{
      if(session===epoch)note.textContent="Откройте «Импорт» и нажмите «Проверить размещения».";
    }
  }
  window.addEventListener("l2-editor",async({detail:{channel,value}})=>{
    if(channel==="world-status"){
      if(toggle.checked&&models.size)note.textContent=value;
      return;
    }
    if(channel!=="world-request"&&channel!=="world-cancel")return;
    const [session,key,id]=value.split(":");
    if(Number(session)!==epoch)return;
    if(channel==="world-cancel"){
      pending.get(key)?.abort();
      pending.delete(key);
      return;
    }
    const job=new AbortController();
    pending.set(key,job);
    let bytes;
    try{
      const fetcher=url=>fetch(url,{signal:job.signal});
      ({bytes}=await loadPreview(models.get(id),[0,0,0],fetcher));
    }catch(error){
      if(!job.signal.aborted)console.warn("Static Mesh",id,error.message);
    }finally{
      if(!job.signal.aborted){
        pending.delete(key);
        packets.push(packet(epoch,Number(key),bytes));
      }
    }
  });
  toggle.onchange=refresh;
  window.addEventListener("l2-glb-update",refresh);
  return refresh();
}
