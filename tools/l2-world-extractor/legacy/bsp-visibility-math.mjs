const f = Math.fround;
const local = ([x,y,z])=>[(x+81920)/100,z/100,(y-147456)/100].map(f);
const world = ([x,y,z])=>[100*x-81920,100*z+147456,100*y].map(f);
const sub = (a,b)=>a.map((x,i)=>x-b[i]);
const dot = (a,b)=>a.reduce((s,x,i)=>s+x*b[i],0);
const cross = ([x,y,z],[a,b,c])=>[y*c-z*b,z*a-x*c,x*b-y*a];
const offset = (a,d,t)=>a.map((x,i)=>f(x+t*d[i]));
const center = vs=>[0,1,2].map(k=>f(vs.reduce((s,p)=>s+p[k],0)/vs.length));

// Parameter along the camera ray, with t=1 at the target. Two-sided, no
// tolerance expansion around an aperture. Only used for interior sightlines.
export function crossing(eye,d,[a,b,c]) {
  const e = sub(b,a), g = sub(c,a), h = cross(d,g), det = dot(e,h);
  if (!det) return null;
  const s = sub(eye,a), q = cross(s,e), u = dot(s,h)/det, v = dot(d,q)/det;
  if (u<0 || v<0 || u+v>1) return null;
  const t = dot(g,q)/det;
  return t>0 ? t : null;
}

export function sightline(eye,target,nodes) {
  const d = sub(target,eye), hits = [];
  for (const {id,portal,vertices} of nodes) {
    const ts = vertices.slice(2).map((p,i)=>crossing(eye,d,[vertices[0],vertices[i+1],p]))
      .filter(t=>t!==null);
    if (ts.length) hits.push({id,portal,t:Math.min(...ts)});
  }
  hits.sort((a,b)=>a.t-b.t);
  const wall = hits.find(h=>!h.portal);
  const portals = hits.filter(h=>h.portal && (!wall || h.t<wall.t)).map(h=>h.id);
  return {portals,wall:wall?.id??null};
}

// Conservative perspective rejection for the 512x384, 60 degree capture.
// A nonzero count doesn't imply any fragment survives depth testing.
export function candidates({positions,indices},eye,target,near) {
  const unit=p=>p.map(x=>x/Math.hypot(...p));
  const forward=unit(sub(target,eye)),right=unit(cross(forward,[0,1,0])),up=cross(right,forward);
  const planes=Array.from({length:positions.length/3},(_,i)=>{
    const p=sub(Array.from(positions.slice(i*3,i*3+3)),eye);
    const x=dot(p,right),y=dot(p,up),z=dot(p,forward),h=z/Math.sqrt(3),w=h*4/3;
    return [z-near,w+x,w-x,h+y,h-y];
  });
  let count=0;
  for (let i=0;i<indices.length;i+=3) {
    const a=planes[indices[i]],b=planes[indices[i+1]],c=planes[indices[i+2]];
    if (!a.some((x,k)=>x<0 && b[k]<0 && c[k]<0)) count++;
  }
  return count;
}

export function difference(a,b) {
  if (!a.length || a.length!==b.length || a.length%4) throw Error('Bad frame size');
  let changed=0,lost=0,gained=0,drawn=0;
  for (let i=0;i<a.length;i+=4) {
    const before=Boolean(a[i]|a[i+1]|a[i+2]), after=Boolean(b[i]|b[i+1]|b[i+2]);
    if (after) drawn++;
    if (before && !after) lost++;
    if (!before && after) gained++;
    if (a[i]!==b[i] || a[i+1]!==b[i+1] || a[i+2]!==b[i+2]) changed++;
  }
  return {changed,lost,gained,drawn};
}

export function compareFrames(frames,shots) {
  const refs = new Map();
  return frames.map(({name,outside},i)=>{
    const [view,mode]=name.split('-');
    const group=view+(mode==='single'||mode==='split'?'-solid':'-zones');
    if (!refs.has(group)) refs.set(group,i);
    const index=refs.get(group);
    const result=difference(shots.get(index),shots.get(i));
    if (i!==index && name===frames[index].name && result.changed)
      throw Error('Unstable repeat '+name);
    if (outside && result.drawn) throw Error('Unexpected coverage '+name);
    if (!outside && !result.drawn && ['open','split','single'].includes(mode)) throw Error('Blank '+name);
    if (mode==='split') {
      const full=difference(shots.get(refs.get(view+'-zones')),shots.get(i));
      result.onlyZ=full.lost;
      result.onlyV198=full.gained;
    }
    return {name,index,...result};
  });
}

export {local,world,sub,offset,center};
