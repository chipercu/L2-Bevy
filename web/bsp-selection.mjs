import {meshHash, runs} from "./bsp-edit-index.mjs";

// Decode only the same immutable BCI1 that the engine identified for this draft.
export async function editorMesh(buffer, base) {
  const digest = new Uint8Array(await crypto.subtle.digest("SHA-256",buffer));
  if (Array.from(digest,n=>n.toString(16).padStart(2,"0")).join("") !== meshHash ||
      base !== "17_22-v1-bf618e63c3ab2c7d")
    throw Error("Для этой сборки BSP нет проверенной привязки граней");
  const view = new DataView(buffer);
  const count = view.getUint32(8,true);
  const triangles = view.getUint32(12,true);
  const points = Array.from({length:count},(_,i)=>
    [0,1,2].map(k=>view.getFloat64(16+24*i+k*8,true)));
  const faces = [], brushes = new Map(), polygons = new Map();
  for(let i=0;i<runs.length;i+=3) {
    const brush=runs[i+1], polygon=runs[i+2], key=brush+"/"+polygon;
    if (!brushes.has(brush)) brushes.set(brush,[]);
    if (!polygons.has(key)) polygons.set(key,[]);
    for(let n=0;n<runs[i];n++) {
      const id=faces.length;
      const vertices=[0,1,2].map(k=>view.getUint32(16+24*count+12*id+4*k,true));
      faces.push({brush,polygon,key,vertices});
      brushes.get(brush).push(id);
      polygons.get(key).push(id);
    }
  }
  if (faces.length!==triangles) throw Error("Неверная таблица граней");
  return {points,faces,brushes,polygons};
}

export function replay(mesh,moves) {
  const points=mesh.points.map(p=>p.slice());
  for(const [hit,target,...delta] of moves) {
    const tri=mesh.faces[hit].vertices;
    const ids=Array.isArray(target)?target:target===3?tri:[tri[target]];
    for(const id of ids) for(let k=0;k<3;k++) points[id][k]+=delta[k]/1000;
  }
  return points;
}

// Cancel only shared indexed edges within each original polygon.
// Distinct source polygons retain their seam, including coplanar neighbors.
export function boundary(mesh,triangles) {
  const edges=new Map();
  for(const id of triangles) {
    const {vertices,key}=mesh.faces[id];
    vertices.forEach((a,k)=>{
      const b=vertices[(k+1)%3];
      const edge=key+"/"+Math.min(a,b)+"/"+Math.max(a,b);
      if (!edges.delete(edge)) edges.set(edge,[a,b]);
    });
  }
  return [...edges.values()];
}

export function pointDistance(p,a,b=a) {
  const dx=b[0]-a[0],dy=b[1]-a[1];
  const t=Math.max(0,Math.min(1,((p[0]-a[0])*dx+(p[1]-a[1])*dy)/(dx*dx+dy*dy||1)));
  return Math.hypot(p[0]-a[0]-t*dx,p[1]-a[1]-t*dy);
}

export function selectGeometry(mesh,hit,mode,mouse,project) {
  const face=mesh.faces[hit];
  if (!face) return null;
  const triangles=mode==="brush"?mesh.brushes.get(face.brush):
    mode==="triangle"?[hit]:mesh.polygons.get(face.key);
  const edges=boundary(mesh,triangles);
  if(mode==="vertex" || mode==="edge") {
    const candidates=mode==="vertex"?[...new Set(edges.flat())].map(i=>[i]):edges;
    let best=null, distance=Infinity;
    for(const ids of candidates) {
      const ps=ids.map(project);
      if(ps.some(p=>!p))continue;
      const d=pointDistance(mouse,...ps);
      if(d<distance){best=ids;distance=d;}
    }
    if(!best)return null;
    return {hit,mode,face,triangles:[],edges:mode==="edge"?[best]:[],
      ids:[...best].sort((a,b)=>a-b)};
  }
  const ids=[...new Set(triangles.flatMap(i=>mesh.faces[i].vertices))].sort((a,b)=>a-b);
  return {hit,mode,face,triangles,edges,ids};
}

export function center(points,ids) {
  return [0,1,2].map(k=>{
    let lo=Infinity, hi=-Infinity;
    for(const id of ids) {
      lo=Math.min(lo,points[id][k]); hi=Math.max(hi,points[id][k]);
    }
    return (lo+hi)/2;
  });
}

// Bevy publishes a column-major clip-from-world matrix. Pointer coordinates
// and projected handle lengths are CSS pixels regardless of device pixel ratio.
export function projection(m,width,height) {
  return p=>{
    const row=i=>m[i]*p[0]+m[i+4]*p[1]+m[i+8]*p[2]+m[i+12];
    const w=row(3);
    if(w<=1e-6)return null;
    const x=row(0)/w,y=row(1)/w;
    return [(1+x)*width/2,(1-y)*height/2,w];
  };
}

export function axisVector(m,screen,width,height,k) {
  const [x,y,w]=screen;
  const j=4*k;
  return [(width/2*m[j]-(x-width/2)*m[j+3])/w,
          (-height/2*m[j+1]-(y-height/2)*m[j+3])/w];
}

export function dragMM([dx,dy],[sx,sy],snap) {
  const length2=sx*sx+sy*sy;
  if(length2<1e-12)return 0;
  const value=1000*(dx*sx+dy*sy)/length2;
  const step=snap?10:0.001;
  return Math.max(-10000,Math.min(10000,Math.round(value/step)*step));
}
