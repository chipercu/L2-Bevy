import {axisVector,dragMM,projection} from "./bsp-selection.mjs";
import {range,tint} from "./light-model.mjs";

const position=l=>[l.x,l.y,l.z];
const colors=["#ff6877","#89ef86","#60b3ff"];
const xy=p=>p[0].toFixed(1)+","+p[1].toFixed(1);
function sphere(project,center,radius){
  let path="";
  for(let axis=0;axis<3;axis++){
    let next="M";
    for(let i=0;i<=72;i++){
      const p=[...center],angle=i*Math.PI/36;
      p[axis]+=radius*Math.cos(angle);
      p[(axis+1)%3]+=radius*Math.sin(angle);
      const screen=project(p);
      if(!screen||screen[2]<0.05){next="M";continue}
      path+=next+xy(screen);
      next="L";
    }
  }
  return '<path d="'+path+'" stroke="#ffce68" opacity=".72" fill="none" stroke-dasharray="5 3"/>';
}
function marker(id,l,p,selected){
  const on=l.type===1&&l.brightness&&l.radius;
  const color=on?tint(l):l.type===6?"#b9b4ff":"#a7b2c1";
  const icon=on?"M0 -10V-7M0 7V10M-10 0H-7M7 0H10M-7 -7L-5 -5M7 -7L5 -5M-7 7L-5 5M7 7L5 5":
    l.type===6?"M-7 0H7":"M-6 6L6 -6";
  return `<g data-lamp="${id}" transform="translate(${xy(p)})" stroke="${color}">
    <title>Источник №${id+1} · ${on?"точечный":l.type===6?"фоновый":"выключен"}</title>
    <circle r="12" fill="#141924" stroke="${selected?"#ffcb52":"#fffb"}" stroke-width="${selected?3:1}"/>
    <circle r="4.5" fill="${on?color:"none"}"/><path d="${icon}" stroke-width="2"/></g>`;
}

export function mountLampGizmo(root,{state,select,change,finish}){
  const canvas=root.querySelector("#scene-canvas");
  const svg=document.createElementNS("http://www.w3.org/2000/svg","svg");
  svg.setAttribute("class","lamp-overlay");
  canvas.parentElement.append(svg);
  let matrix,drag,vectors={};
  function draw(){
    const {active,lights,id,op}=state();
    if(!active||!matrix||!lights.length){svg.replaceChildren();return}
    const w=canvas.clientWidth,h=canvas.clientHeight;
    const project=projection(matrix,w,h);
    const points=lights.map(l=>project(position(l)));
    const visible=points.map((p,i)=>i).filter(i=>{
      const p=points[i];
      return p&&p[0]>=0&&p[0]<=w&&p[1]>=0&&p[1]<=h;
    }).sort((i,j)=>points[j][2]-points[i][2]);
    let html=visible.filter(i=>i!==id).map(i=>marker(i,lights[i],points[i],false)).join("");
    if(visible.includes(id)){
      const l=lights[id],c=points[id],r=range(l);
      html=sphere(project,position(l),r)+html+marker(id,l,c,true);
      vectors={};
      const handle=(key,v,len,color,label,head)=>{
        const [dx,dy]=v,n=Math.hypot(dx,dy);
        if(n<0.1)return;
        vectors[key]=v;
        const x=c[0]+len*dx/n,y=c[1]+len*dy/n;
        const line="M"+xy(c)+"L"+xy([x,y]);
        html+=`<g data-handle="${key}" stroke="${color}" fill="${color}">
          <path d="${line}" stroke="transparent" stroke-width="15"/>
          <path d="${line}" stroke-width="3"/>
          <path transform="translate(${x},${y}) rotate(${Math.atan2(dy,dx)*180/Math.PI})" d="${head}"/>
          <text x="${x}" y="${y-12}" text-anchor="middle" stroke="#151b22" stroke-width="3" paint-order="stroke">${label}</text></g>`;
      };
      if(op==="move"){
        for(const [i,key] of ["x","y","z"].entries()){
          handle(key,axisVector(matrix,c,w,h,i),74,colors[i],key.toUpperCase(),"M7 0L-8 -6V6Z");
        }
      }else{
        // Camera right projects at constant depth. Keep the grip reachable inside large lights.
        const ppm=Math.hypot(matrix[0],matrix[4],matrix[8])*w/(2*c[2]);
        const sign=c[0]>w/2?-1:1;
        handle("radius",[sign*ppm,0],Math.min(Math.max(50,ppm*r),Math.max(w-c[0],c[0])-45),
          "#ffd16f",r.toFixed(2)+" м","M-9 0L0 -9L9 0L0 9Z");
      }
    }
    svg.innerHTML=html;
  }
  window.addEventListener("l2-editor",({detail})=>{
    if(detail.channel==="bsp-view"){matrix=JSON.parse(detail.value);if(state().active)draw()}
  });
  new ResizeObserver(draw).observe(canvas);
  svg.onpointerdown=e=>{
    if(e.button!==0||drag)return;
    e.preventDefault();
    canvas.focus();
    const lamp=e.target.closest("[data-lamp]"),key=e.target.closest("[data-handle]")?.dataset.handle;
    if(lamp)return select(+lamp.dataset.lamp);
    if(!key)return;
    const {id,lights}=state();
    drag={pointer:e.pointerId,key,vector:vectors[key],x:e.clientX,y:e.clientY,start:lights[id][key]};
    if(e.isTrusted)svg.setPointerCapture(e.pointerId);
  };
  svg.onpointermove=e=>{
    if(!drag||drag.pointer!==e.pointerId)return;
    const {x,y,start,vector,key}=drag;
    const factor=e.shiftKey?0.1:1;
    const dx=(e.clientX-x)*factor,dy=(e.clientY-y)*factor;
    const meters=key==="radius"?dx/vector[0]:dragMM([dx,dy],vector,e.ctrlKey)/1000;
    change(key,key==="radius"?Math.max(4,Math.min(96,start+meters*4)):start+meters);
  };
  function end(cancel=false){
    if(!drag)return false;
    const {pointer}=drag;
    drag=null;
    if(svg.hasPointerCapture(pointer))svg.releasePointerCapture(pointer);
    finish(cancel);
    return true;
  }
  window.addEventListener("blur",()=>end(true));
  svg.onpointerup=e=>{if(e.pointerId===drag?.pointer)end()};
  svg.onpointercancel=svg.onlostpointercapture=e=>{if(e.pointerId===drag?.pointer)end(true)};
  return {draw,end};
}
