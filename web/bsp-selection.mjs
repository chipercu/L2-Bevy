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
  return {base,points,faces,brushes,polygons};
}

export function transform(point,pivot,op,values) {
  if(op==="move")return point.map((v,k)=>v+values[k]/1000);
  if(op==="scale")return point.map((v,k)=>pivot[k]+(v-pivot[k])*values[k]);
  const p=point.map((v,k)=>v-pivot[k]);
  for(let k=0;k<3;k++) {
    const i=(k+1)%3,j=(k+2)%3,r=values[k]*Math.PI/180;
    const c=Math.cos(r),s=Math.sin(r);
    [p[i],p[j]]=[p[i]*c-p[j]*s,p[i]*s+p[j]*c];
  }
  return p.map((v,k)=>v+pivot[k]);
}

function normal(points,ids){
  const [a,b,c]=ids.map(i=>points[i]);
  return [0,1,2].map(k=>{
    const i=(k+1)%3,j=(k+2)%3;
    return (b[i]-a[i])*(c[j]-a[j])-(b[j]-a[j])*(c[i]-a[i]);
  });
}

export function replay(mesh,moves,offsets=new Map()) {
  if(!Array.isArray(moves)||moves.length>512||JSON.stringify(moves).length>2*1024*1024)
    throw Error("Превышен лимит правок");
  const points=mesh.points.map(p=>p.slice());
  if(!mesh.adjacent){
    mesh.adjacent=points.map(()=>[]);
    for(const {vertices} of mesh.faces)for(const i of vertices)mesh.adjacent[i].push(vertices);
  }
  const adjacent=mesh.adjacent;
  for(const row of moves) {
    if(Array.isArray(row)&&row[0]==="uv"){
      const [,key,u,v]=row;
      const ids=mesh.polygons?.get(key);
      const face=mesh.faces[ids?.[0]]??mesh.faces.find(f=>f.retired&&f.key===key);
      if(row.length!==4||typeof key!=="string"||!face?.size||face.kind!=="solid"||
         ![u,v].every(n=>Number.isFinite(n)&&Math.abs(n)<=16384))
        throw Error("Проверьте грань и смещение UV до 16 384 текселей");
      offsets.set(key,[u,v]);
      continue;
    }
    if(!Array.isArray(row)||![5,6].includes(row.length))throw Error("Неверная запись правки");
    const [hit,target,x,y,z,op="move"]=row,values=[x,y,z];
    const tri=mesh.faces[hit]?.vertices;
    if(!Number.isInteger(hit)||!tri||!["move","rotate","scale"].includes(op)||
       !values.every(v=>Number.isFinite(v)&&(op==="scale"?v>=0.01&&v<=100:Math.abs(v)<=(op==="move"?10000:360)))||
       values.every(v=>v===(op==="scale"?1:0)))throw Error("Проверьте параметры трансформации");
    if(Array.isArray(target)?!target.length||target.some((v,i)=>!Number.isInteger(v)||!points[v]||i&&v<=target[i-1]):
       !Number.isInteger(target)||target<0||target>3)throw Error("Неверные номера вершин");
    const ids=Array.isArray(target)?target:target===3?tri:[tri[target]];
    const pivot=center(points,ids);
    const touched=new Set(ids);
    const guard=new Map();
    for(const id of ids)for(const face of adjacent[id]) {
      if(!guard.has(face)&&!face.every(i=>touched.has(i)))guard.set(face,normal(points,face));
    }
    for(const id of ids)points[id]=transform(points[id],pivot,op,values);
    for(const [face,n] of guard) {
      const after=normal(points,face);
      if(!(n.reduce((sum,v,i)=>sum+v*after[i],0)>0))throw Error("Изменение переворачивает соседнюю грань");
    }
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
  if (!face||face.retired) return null;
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
