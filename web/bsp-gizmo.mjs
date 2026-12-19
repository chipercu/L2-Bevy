import {axisVector, center, dragMM, projection, selectGeometry} from "./bsp-selection.mjs";

const colors=["#ff5969","#7ede82","#5ea9ff"];
const add=(p,d)=>p.map((v,i)=>v+d[i]/1000);
const zero=[0,0,0];

export function mountGizmo(root,{enabled,pick,commit,changed,preview}) {
  const canvas=root.querySelector("#scene-canvas");
  const overlay=document.createElementNS("http://www.w3.org/2000/svg","svg");
  overlay.setAttribute("class","bsp-overlay");
  overlay.setAttribute("aria-label","Перемещение по осям");
  canvas.parentElement.append(overlay);
  let matrix,mesh,points,selection=null,mode="face",cursor,drag;
  let axes=[];
  const size=()=>[canvas.clientWidth,canvas.clientHeight];
  const coords=e=>{
    const rect=canvas.getBoundingClientRect();
    return [e.clientX-rect.left,e.clientY-rect.top];
  };
  function draw(delta=zero) {
    axes=[];
    if (!matrix || !selection) {overlay.replaceChildren();return;}
    const [width,height]=size();
    const project=projection(matrix,width,height);
    const projected=new Map();
    const vertex=id=>{
      if(!projected.has(id))projected.set(id,project(add(points[id],delta)));
      return projected.get(id);
    };
    const xy=p=>p[0].toFixed(2)+","+p[1].toFixed(2);
    let fill="",outline="";
    for(const id of selection.triangles) {
      const tri=mesh.faces[id].vertices.map(vertex);
      if(tri.every(Boolean))fill+="M"+tri.map(xy).join("L")+"Z";
    }
    for(const [i,j] of selection.edges) {
      const a=vertex(i),b=vertex(j);
      if(a&&b)outline+="M"+xy(a)+"L"+xy(b);
    }
    const pivot=project(add(center(points,selection.ids),delta));
    let html='<path d="'+fill+'" fill="#ffae39" fill-opacity=".23"/>'+
      '<path d="'+outline+'" stroke="#241804" stroke-width="4" fill="none"/>'+
      '<path d="'+outline+'" stroke="#ffbb49" stroke-width="'+(mode==="edge"?4:2)+'" fill="none"/>';
    if(pivot) {
      const [x,y]=pivot;
      html+='<circle cx="'+x+'" cy="'+y+'" r="5" stroke="#181f29" stroke-width="2" fill="#ffbb49"/>';
      const vectors=colors.map((_,k)=>axisVector(matrix,pivot,width,height,k));
      const scale=Math.max(...vectors.map(v=>Math.hypot(...v)));
      for(const [k,v] of vectors.entries()) {
        const len=Math.hypot(...v);
        if(len<scale*0.025 || len<1e-6)continue;
        axes[k]=v;
        const a=Math.atan2(v[1],v[0])*180/Math.PI;
        const end=40+42*len/scale;
        const color=drag?.axis===k?"#fff":colors[k];
        html+=`<g data-axis="${k}" transform="translate(${x} ${y}) rotate(${a})" stroke-linecap="round">
          <path d="M10 0H${end}" stroke="transparent" stroke-width="16" pointer-events="stroke"/>
          <path d="M10 0H${end}" stroke="#10151d" stroke-width="5"/>
          <path d="M10 0H${end}" stroke="${color}" stroke-width="3"/>
          <path d="M${end+5} 0l-15 -6v12Z" fill="${color}" stroke="#121820"/>
          <g transform="translate(${end+16} 0) rotate(${-a})">
            <circle r="10" fill="#121821" stroke="${color}"/>
            <text text-anchor="middle" y="4" fill="${color}" font-size="12" font-weight="700">${"XYZ"[k]}</text>
          </g></g>`;
      }
    }
    overlay.innerHTML=html;
  }
  function cancel() {
    if(!drag)return;
    const id=drag.pointer;
    drag=null;
    if(overlay.hasPointerCapture(id))overlay.releasePointerCapture(id);
    preview(null);
    draw();
  }
  function choose(hit) {
    cancel();
    const [w,h]=size();
    const project=matrix && projection(matrix,w,h);
    selection=project && mesh && hit!==null ?
      selectGeometry(mesh,hit,mode,cursor||[w/2,h/2],i=>project(points[i])) : null;
    changed(selection,selection?center(points,selection.ids):null);
    draw();
  }
  canvas.addEventListener("pointerdown",e=>{
    if(e.button!==0 || !e.isPrimary || !enabled() || !mesh || !matrix || document.pointerLockElement)return;
    canvas.focus();
    cursor=coords(e);
    const [w,h]=size();
    pick(cursor[0]/w,cursor[1]/h);
  },true);
  overlay.addEventListener("pointerdown",e=>{
    const handle=e.target.closest("[data-axis]");
    if(!handle || !enabled() || drag || e.button!==0)return;
    e.preventDefault();
    const axis=Number(handle.dataset.axis);
    drag={axis,vector:axes[axis],start:coords(e),pointer:e.pointerId,delta:[...zero]};
    overlay.setPointerCapture(e.pointerId);
  });
  function update(e) {
    if(drag?.pointer!==e.pointerId)return;
    const [x,y]=coords(e);
    const {start,axis,vector,delta}=drag;
    const precision=e.shiftKey?0.01:1;
    delta[axis]=dragMM([(x-start[0])*precision,(y-start[1])*precision],vector,e.ctrlKey);
    preview(delta);
    draw(delta);
  }
  overlay.addEventListener("pointermove",update);
  overlay.addEventListener("pointerup",e=>{
    if(drag?.pointer!==e.pointerId)return;
    update(e);
    const {delta}=drag;
    cancel();
    if(enabled() && delta.some(Boolean))commit(delta);
  });
  overlay.addEventListener("pointercancel",cancel);
  overlay.addEventListener("lostpointercapture",cancel);
  window.addEventListener("blur",cancel);
  window.addEventListener("keydown",e=>{
    if(e.key==="Escape")cancel();
    if(e.code==="KeyP")cursor=null;
  },true);
  new ResizeObserver(()=>{cancel();draw();}).observe(canvas);
  return {
    view(m){matrix=m;draw(drag?.delta);},
    geometry(data,current) {
      mesh=data;points=current;
      if(!mesh){cursor=null;matrix=null;choose(null);}
      else if(selection){changed(selection,center(points,selection.ids));draw();}
    },
    mode(next){mode=next;choose(selection?.hit??null);},
    select(hit){choose(hit);},
    cancel
  };
}
