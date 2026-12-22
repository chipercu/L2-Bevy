import {projection,axisVector,dragMM} from "./bsp-selection.mjs";

const colors=["#ff6877","#89ef86","#60b3ff"];
const axes=["X","Y","Z"];
export const rowId=(region,ref)=>region.split("_").map(v=>Number(v).toString(16).padStart(4,"0")).join("")+ref.toString(16).padStart(8,"0");
const flatten=a=>[...a.position,...a.rotation,...a.scale];
const fromArray=v=>({position:v.slice(0,3),rotation:v.slice(3,7),scale:v.slice(7)});
const world=(entry,a)=>entry.origin.map((v,i)=>v+a.position[i]);

export function validPose(v,base){
  return Array.isArray(v)&&v.length===10&&v.every(x=>Number.isFinite(Math.fround(x)))&&
    Math.abs(Math.hypot(...v.slice(3,7))-1)<1e-5&&
    base.scale.every((s,i)=>Math.sign(s)===Math.sign(Math.fround(v[i+7]))&&Math.abs(v[i+7]/s)<=1000);
}

function rotate(q,v){
  const cross=(a,b)=>[0,1,2].map(i=>a[(i+1)%3]*b[(i+2)%3]-a[(i+2)%3]*b[(i+1)%3]);
  const u=cross(q,v),w=cross(q,u);
  return v.map((x,i)=>x+2*(q[3]*u[i]+w[i]));
}

export function modify(start,mode,i,amount){
  const a=fromArray(flatten(start));
  if(mode==="move")a.position[i]+=amount;
  if(mode==="scale")a.scale[i]*=Math.exp(Math.max(-5,Math.min(5,amount)));
  if(mode==="turn"){
    // Pre-multiply by a world-axis rotation. Scale remains in local axes.
    const q=start.rotation,r=a.rotation,s=Math.sin(amount/2),c=Math.cos(amount/2);
    const j=(i+1)%3,k=(i+2)%3;
    r[i]=c*q[i]+s*q[3];r[j]=c*q[j]-s*q[k];r[k]=c*q[k]+s*q[j];r[3]=c*q[3]-s*q[i];
    const length=Math.hypot(...r);
    a.rotation=r.map(x=>x/length);
  }
  return a;
}

// YXZ Euler display in scene axes. Keep the stored quaternion until an angle changes.
export function degrees([x,y,z,w]){
  const factor=2/(x*x+y*y+z*z+w*w);
  const pitch=Math.max(-1,Math.min(1,factor*(w*x-y*z)));
  const singular=Math.abs(pitch)>1-1e-12;
  return [
    Math.asin(pitch),
    singular?Math.atan2(factor*(w*y-x*z),1-factor*(y*y+z*z)):
      Math.atan2(factor*(x*z+w*y),1-factor*(x*x+y*y)),
    singular?0:Math.atan2(factor*(x*y+w*z),1-factor*(x*x+z*z))
  ].map(r=>r*180/Math.PI);
}
export function orientation(angles){
  const t=angles.map(v=>(v%360)*Math.PI/360);
  const [a,b,c]=t.map(Math.cos),[x,y,z]=t.map(Math.sin);
  return [x*b*c+a*y*z,a*y*c-x*b*z,a*b*z-x*y*c,a*b*c+x*y*z];
}
export function fieldPose(entry,field,axis,value,angles=degrees(entry.a.rotation)){
  const next=fromArray(flatten(entry.a));
  if(field==="position")next.position[axis]=value-entry.origin[axis];
  if(field==="scale")next.scale[axis]=value;
  if(field==="rotation")next.rotation=orientation(angles.map((v,i)=>i===axis?value:v));
  return validPose(flatten(next),entry.original)?next:null;
}

export function mountMeshGizmo(panel,canvas,draw,hit){
  const bar=panel.querySelector("[data-mesh-edit]");
  const note=bar.querySelector("output");
  const queue=globalThis.l2MeshEdits=[];
  let epoch,entries=new Map(),id,mode="move",handles=[],drag,undo=[],pending,revision;
  const send=(cmd,replace=false)=>{
    if(replace&&queue.at(-1)?.startsWith("pose:"+epoch+":"+id+":"))queue.pop();
    queue.push(cmd);
  };
  const key=()=> "l2:mesh:v1:"+revision;
  let changes={};
  function snapshot(data,session){
    end(true);
    epoch=session;entries.clear();queue.length=0;pending=null;handles=[];undo=[];redo=[];
    if(data){
      if(revision!==data.revision){
        revision=data.revision;changes={};
        try{changes=JSON.parse(localStorage.getItem(key())||"{}")??{};}catch{}
      }
      for(const region of data.regions)for(const chunk of region.chunks)for(const a of chunk.instances){
        const original=fromArray(flatten(a)),saved=changes[a.instanceId];
        if(saved?.asset===a.assetId&&validPose(saved.pose,a))Object.assign(a,fromArray(saved.pose));
        entries.set(a.instanceId,{a,original,origin:chunk.origin});
      }
    }
    choose(id);
    draw();
  }
  function choose(next){
    end(true);pending=null;
    if(id!==next){undo=[];redo=[];rotation=null;}
    id=next;
    bar.hidden=!entries.has(id);
    if(entries.size)send("select:"+epoch+":"+(bar.hidden?"":id));
    update();
  }
  const fields=bar.querySelector("[data-fields]");
  const labels={position:"Положение, м",rotation:"Поворот, °",scale:"Масштаб"};
  fields.innerHTML=Object.entries(labels).map(([field,label])=>
    '<fieldset><legend>'+label+'</legend>'+axes.map((axis,i)=>
      '<label>'+axis+'<input type="number" step="any" data-field="'+field+'" data-axis="'+i+'" aria-label="'+label+' '+axis+'"></label>').join("")+'</fieldset>'
  ).join("");
  let redo=[],angles,rotation;
  const notify=()=>panel.dispatchEvent?.(new CustomEvent("mesh-state",{bubbles:true}));
  function update(){
    notify();
    const e=entries.get(id);
    if(!e)return;
    if(rotation!==e.a.rotation){
      rotation=e.a.rotation;angles=degrees(rotation);
    }
    const pose={position:world(e,e.a),rotation:angles,scale:e.a.scale};
    for(const input of bar.querySelectorAll("[data-field]")){
      const n=pose[input.dataset.field][+input.dataset.axis];
      input.value=String(input.dataset.field==="scale"&&Math.abs(n)<1e-6?n:+n.toFixed(6));
    }
    note.textContent="";
  }
  fields.onkeydown=e=>{
    if(e.key==="Escape"){update();e.target.blur();}
    else if(e.key==="Enter"){e.preventDefault();e.target.blur();}
    e.stopPropagation();
  };
  fields.onchange=({target})=>{
    const e=entries.get(id);
    if(!e||drag)return;
    const {field,axis}=target.dataset,i=+axis;
    const next=fieldPose(e,field,i,target.valueAsNumber,angles);
    if(!next){
      update();
      note.textContent=field==="scale"?"Укажите ненулевой масштаб с исходным знаком (до 1000×).":"Введите конечное число.";
      return;
    }
    remember(fromArray(flatten(e.a)));
    if(field==="rotation"){angles[i]=target.valueAsNumber;rotation=next.rotation;}
    apply(next);save();
  };
  function apply(next){
    const e=entries.get(id);
    if(!validPose(flatten(next),e.original))return;
    Object.assign(e.a,next);
    send("pose:"+epoch+":"+id+":"+flatten(next).join(","),true);
    update();draw();
  }
  function remember(a){redo=[];undo.push(a);if(undo.length>50)undo.shift();}
  function save(){
    const e=entries.get(id);
    if(!e)return;
    const pose=flatten(e.a),base=flatten(e.original);
    if(pose.every((v,i)=>v===base[i]))delete changes[id];
    else changes[id]={asset:e.a.assetId,pose};
    try{localStorage.setItem(key(),JSON.stringify(changes));}
    catch{note.textContent+="\nХранение недоступно, правка действует до перезагрузки.";}
  }
  const modes={move:"move",rotate:"turn",scale:"scale"};
  function enabled(key){
    return entries.has(id)&&!!(modes[key]||key==="undo"&&undo.length||key==="redo"&&redo.length);
  }
  function action(key){
    if(!enabled(key))return;
    end(true);
    if(modes[key]){mode=modes[key];notify();draw();return;}
    const [source,dest]=key==="undo"?[undo,redo]:[redo,undo];
    dest.push(fromArray(flatten(entries.get(id).a)));
    apply(source.pop());save();
  }
  bar.onclick=e=>{
    if(drag||!entries.has(id)||!e.target.closest("[data-reset]"))return;
    const entry=entries.get(id);
    remember(fromArray(flatten(entry.a)));apply(entry.original);save();
  };
  window.addEventListener("keydown",e=>{
    if(!entries.has(id)||e.altKey||document.pointerLockElement||
       panel.closest(".game,.playing")||e.target.closest?.("input,select,textarea,[contenteditable]"))return;
    const key=e.ctrlKey||e.metaKey?(e.code==="KeyZ"?(e.shiftKey?"redo":"undo"):null):
      ({KeyG:"move",KeyR:"rotate",KeyS:"scale"})[e.code];
    if(!key)return;
    e.preventDefault();e.stopImmediatePropagation();
    if(!e.repeat)action(key);
  },true);
  function paint(ctx,matrix,w,h){
    handles=[];
    const e=entries.get(id);
    if(!e)return;
    const center=projection(matrix,w,h)(world(e,e.a));
    if(!center)return;
    const [x,y]=center;
    const basis=axes.map((_,i)=>axisVector(matrix,center,w,h,i));
    ctx.save();ctx.font="bold 13px sans-serif";ctx.lineJoin="round";ctx.lineCap="round";
    for(let i=0;i<3;i++){
      const local=rotate(e.a.rotation,axes.map((_,j)=>Number(i===j)));
      const v=mode==="scale"?[0,1].map(k=>basis.reduce((s,b,j)=>s+b[k]*local[j],0)):basis[i];
      const len=Math.hypot(...v);
      if(len<0.01)continue;
      const [u,t]=v.map(c=>c/len);
      // Keep the grip inside the viewport when the pivot approaches an edge.
      const room=(p,d,size)=>Math.abs(d)<1e-6?Infinity:((d>0?size-18:18)-p)/d;
      const l=Math.min(76,room(x,u,w),room(y,t,h));
      if(l<18)continue;
      const px=x+u*l,py=y+t*l;
      handles.push({i,v,u,t,x,y,l});
      ctx.save();ctx.translate(x,y);ctx.rotate(Math.atan2(t,u));
      ctx.beginPath();ctx.moveTo(0,0);ctx.lineTo(l,0);
      ctx.strokeStyle="#101925";ctx.lineWidth=6;ctx.stroke();
      ctx.strokeStyle=ctx.fillStyle=colors[i];ctx.lineWidth=3;ctx.stroke();
      ctx.beginPath();
      if(mode==="move"){ctx.moveTo(l+9,0);ctx.lineTo(l-7,6);ctx.lineTo(l-7,-6);}
      else if(mode==="scale")ctx.rect(l-6,-6,12,12);
      else ctx.arc(l,0,7,0,Math.PI*2);
      ctx.closePath();ctx.fill();ctx.restore();
      ctx.strokeStyle="#101925";ctx.lineWidth=3;ctx.fillStyle=colors[i];
      ctx.strokeText(axes[i],px+12,py-6);ctx.fillText(axes[i],px+12,py-6);
    }
    ctx.restore();
  }
  function down(event,x,y,fallback){
    if(drag)return;
    for(const h of handles.slice().reverse()){
      const dx=x-h.x,dy=y-h.y,p=dx*h.u+dy*h.t;
      if(p<13||p>h.l+11||Math.abs(dx*h.t-dy*h.u)>10)continue;
      drag={...h,start:fromArray(flatten(entries.get(id).a)),x:event.clientX,y:event.clientY,pointer:event.pointerId};
      if(event.isTrusted)canvas.setPointerCapture(event.pointerId);
      event.preventDefault();event.stopImmediatePropagation();return;
    }
    if(!entries.size){hit(null,fallback);return;}
    pending={fallback};
    send("pick:"+epoch+"::"+[2*x/canvas.clientWidth-1,1-2*y/canvas.clientHeight]);
  }
  function end(cancel){
    if(!drag)return;
    const {pointer,start}=drag;
    drag=null;
    if(canvas.hasPointerCapture(pointer))canvas.releasePointerCapture(pointer);
    if(cancel)apply(start);
    else{remember(start);update();save();}
  }
  canvas.addEventListener("pointermove",e=>{
    if(e.pointerId!==drag?.pointer)return;
    const {x,y,v,u,t,i,start}=drag;
    const f=e.shiftKey?0.1:1,dx=(e.clientX-x)*f,dy=(e.clientY-y)*f;
    let amount=dragMM([dx,dy],v,e.ctrlKey)/1000;
    if(mode!=="move"){
      amount=(dx*u+dy*t)*(mode==="turn"?Math.PI/180:0.01);
      const step=mode==="turn"?Math.PI/12:Math.log(1.1);
      if(e.ctrlKey)amount=Math.round(amount/step)*step;
    }
    apply(modify(start,mode,i,amount));
    e.preventDefault();e.stopImmediatePropagation();
  },true);
  canvas.addEventListener("pointerup",e=>{if(e.pointerId===drag?.pointer)end(false);});
  for(const name of ["pointercancel","lostpointercapture"])canvas.addEventListener(name,e=>{
    if(e.pointerId===drag?.pointer)end(true);
  });
  window.addEventListener("blur",()=>end(true));
  window.addEventListener("keydown",e=>{if(drag&&e.key==="Escape"){end(true);e.preventDefault();e.stopImmediatePropagation();}},true);
  window.addEventListener("l2-editor",({detail:{channel,value}})=>{
    if(channel!=="mesh-picked"||!pending)return;
    const [session,found]=value.split(":");
    if(+session!==epoch)return;
    const {fallback}=pending;pending=null;
    hit(entries.has(found)?found:null,fallback);
  });
  return {enabled,action,pressed:key=>modes[key]===mode,snapshot,choose,paint,down,point:key=>{
    const e=entries.get(key);return e&&world(e,e.a);
  }};
}
