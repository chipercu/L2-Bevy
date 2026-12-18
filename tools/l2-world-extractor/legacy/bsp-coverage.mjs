// Areas of the two projected unions and their intersection. Split at every
// endpoint and crossing so vertical interval lengths are affine in each slab.
export function coverage(a, b) {
  const area = layerAreas([a,b]);
  return {onlyZ:area[1],onlyV198:area[2],common:area[3]};
}

// Each bit denotes membership in the union of one layer.
export function layerAreas(layers,onCell) {
  if (!layers.length || layers.length>8) throw Error('Invalid coverage layer count');
  const cuts = new Set(), edges = [];
  for (const [layer, mesh] of layers.entries()) {
    for (const tri of mesh) {
      for (let i=0; i<3; i++) {
        let [x,y] = tri[i], [u,v] = tri[(i+1)%3];
        cuts.add(x);
        if (x === u) continue;
        if (x > u) [x,y,u,v] = [u,v,x,y];
        const slope = (v-y)/(u-x);
        edges.push({x,u,slope,tri,layer,at:t=>y+(t-x)*slope});
      }
    }
  }
  edges.sort((p,q)=>p.x-q.x);
  for (let i=0; i<edges.length; i++) {
    const p = edges[i];
    for (let j=i+1; j<edges.length && edges[j].x<p.u; j++) {
      const q = edges[j];
      if (p.slope === q.slope) continue;
      const t = q.x + (q.at(q.x)-p.at(q.x))/(p.slope-q.slope);
      if (t>q.x && t<Math.min(p.u,q.u)) cuts.add(t);
    }
  }
  const xs = [...cuts].sort((x,y)=>x-y);
  const area = Array(1<<layers.length).fill(0);
  for (let i=1; i<xs.length; i++) {
    const l=xs[i-1], r=xs[i], mid=(l+r)/2;
    const events = [];
    for (const e of edges) {
      if (e.x>l) break;
      if (e.u>=r) events.push({y:e.at(mid),layer:e.layer,tri:e.tri});
    }
    events.sort((p,q)=>p.y-q.y);
    const active = layers.map(()=>new Set());
    let prev = 0, mask = 0;
    for (const {y,layer,tri} of events) {
      if (mask) {
        const size = (r-l)*(y-prev);
        area[mask] += size;
        if (size>0) onCell?.(mask,size,mid,(y+prev)/2,active);
      }
      if (!active[layer].delete(tri)) active[layer].add(tri);
      if (active[layer].size) mask |= 1<<layer;
      else mask &= ~(1<<layer);
      prev = y;
    }
    if (active.some(s=>s.size)) throw Error('Unpaired slice');
  }
  return area;
}

const sub = (a,b) => a.map((x,i)=>x-b[i]);
const dot = (a,b) => a.reduce((s,x,i)=>s+x*b[i],0);
const cross = ([x,y,z],[u,v,w]) => [y*w-z*v,z*u-x*w,x*v-y*u];
const unit = v => v.map(x=>x/Math.hypot(...v));

export function faceFrame(reference,v) {
  const all = [...reference,...v];
  let size=0, origin, normal, axis;
  for (const [a,b,c] of all) {
    const n = cross(sub(b,a),sub(c,a));
    if (Math.hypot(...n)>size) {
      size = Math.hypot(...n);
      origin = a;
      normal = unit(n);
      axis = unit(sub(b,a));
    }
  }
  if (!size) throw Error('Face has no plane');
  const second = cross(normal,axis);
  return {origin,normal,axis,second};
}

export function compareFace(z,v,reference=z) {
  const {origin,normal,axis,second} = faceFrame(reference,v);
  let depth=0;
  const project = tris=>tris.map(tri=>tri.map(p=>{
    const d = sub(p,origin);
    depth = Math.max(depth,Math.abs(dot(normal,d)));
    return [dot(axis,d),dot(second,d)];
  }));
  const bounds = tris=>tris.length ? [Math.min,Math.max].map(fn=>
    [0,1,2].map(k=>fn(...tris.flat().map(p=>p[k])))) : null;
  const areas = coverage(project(z),project(v));
  if (![depth,...Object.values(areas)].every(Number.isFinite)) throw Error('Invalid projection');
  return {z:z.length,v198:v.length,zBounds:bounds(z),v198Bounds:bounds(v),depth,...areas};
}
