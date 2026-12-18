// Diagnostic area of V198-only coverage with a nearby, oppositely wound V198 face.
// Distances are measured along the V203 projection normal. Never weld vertices.
import {faceFrame,layerAreas} from './bsp-coverage.mjs';
import {locate} from './bsp-zone-audit.mjs';

const sub = (a,b)=>a.map((x,i)=>x-b[i]);
const dot = (a,b)=>a.reduce((s,x,i)=>s+x*b[i],0);
const cross = ([x,y,z],[u,v,w])=>[y*w-z*v,z*u-x*w,x*v-y*u];
const bounds = pts=>[Math.min,Math.max].map(f=>[0,1,2].map(k=>f(...pts.map(p=>p[k]))));
const overlaps = (a,b,gap)=>a[0].every((x,k)=>x<=b[1][k]+gap && b[0][k]<=a[1][k]+gap);
export const widthsMM = Object.freeze([0.01,0.1,1,2,4]);

export function indexReplay(faces) {
  const rows = [];
  for (const [key,{v}] of faces) for (const tri of v) {
    const [a,b,c] = tri, n = cross(sub(b,a),sub(c,a));
    const size = Math.hypot(...n);
    if (size>0) rows.push({key,tri,normal:n.map(x=>x/size),box:bounds(tri)});
  }
  return rows;
}

// One interior point of the largest unambiguous scan cell for this peer.
// Intersect the projection line with each triangle's actual plane.
function probe(cell,frame,sign,source) {
  const {origin,axis,second,normal} = frame;
  const p = origin.map((x,i)=>x+cell.x*axis[i]+cell.y*second[i]);
  const direction = normal.map(x=>x*sign);
  const depth = row=>dot(sub(row.tri[0],p),row.normal)/dot(direction,row.normal);
  const a = depth(cell.own), b = depth(cell.other);
  const at = distance=>{
    const [x,y,z] = p.map((v,i)=>v+distance*direction[i]);
    return [x,z,y].map((v,i)=>100*v+source.origin[i]);
  };
  const points = [Math.min(a,b)-0.005,(a+b)/2,Math.max(a,b)+0.005].map(at);
  const hits = points.map(q=>locate(source.nodes,q,true));
  const stable = hits.every(({leaf,zone},i)=>{
    const hit = locate(source.nodes,points[i],false);
    return hit.zone===zone && hit.leaf===leaf;
  });
  return {pointUE:points[1],signedDistanceMM:(b-a)*1000,hits,stable};
}

export function opposedLayers(index,key,{z,v},original,maxWidth=widthsMM.at(-1)) {
  const {origin,normal,axis,second} = faceFrame(z,v);
  const project = tri=>tri.map(p=>{
    const d = sub(p,origin);
    return [dot(axis,d),dot(second,d)];
  });
  const box = bounds(v.flat()), gap = maxWidth/1000;
  const primary = faceFrame([],v);
  const sign = Math.sign(dot(normal,primary.normal));
  // Both sets of triangles must fit entirely into the same slab.
  const near = [];
  for (const row of index) {
    if (!overlaps(box,row.box,gap)) continue;
    const alignment = sign*dot(row.normal,normal), own = key===row.key;
    if ((own?alignment:-alignment)<0.999999) continue;
    const mm = 2000*Math.max(...row.tri.map(p=>Math.abs(dot(sub(p,primary.origin),normal))));
    if (mm<=maxWidth) near.push({key:row.key,mm,own,tri:project(row.tri),row});
  }
  return {a:original.map(project),b:v.map(project),near,box,sign,frame:{origin,axis,second,normal}};
}

export function measureOpposed(index,key,{z,v},original,onlyV198,source) {
  const {a,b,near,box,sign,frame} = opposedLayers(index,key,{z,v},original);
  const opposed = widthsMM.map(width=>{
    const own = near.filter(t=>t.own && t.mm<=width).map(t=>t.tri);
    const other = near.filter(t=>!t.own && t.mm<=width).map(t=>t.tri);
    if (!own.length || !other.length) return 0;
    // In V198, inside both slab layers, outside this key's original mesh.
    return layerAreas([a,b,own,other])[14];
  });
  if (opposed.some((x,i)=>!Number.isFinite(x) || x>onlyV198+1e-8 ||
      (i && x<opposed[i-1]-1e-8))) throw Error('Inconsistent coverage '+key);
  // Per-peer areas can overlap. Never add them to obtain the union.
  const peers = [];
  if (opposed.at(-1)>0) {
    const own = near.filter(t=>t.own).map(t=>t.tri);
    const triangles = new Map(near.map(t=>[t.tri,t.row]));
    for (const peer of new Set(near.filter(t=>!t.own).map(t=>t.key))) {
      const other = near.filter(t=>t.key===peer).map(t=>t.tri);
      let cell;
      const area = layerAreas([a,b,own,other],(mask,size,x,y,active)=>{
        if (mask!==14 || size<=(cell?.size??0) || active[2].size!==1 || active[3].size!==1) return;
        cell = {x,y,size,own:triangles.get([...active[2]][0]),other:triangles.get([...active[3]][0])};
      })[14];
      if (area>0) peers.push({peer,area,sample:cell ? probe(cell,frame,sign,source) : null});
    }
  }
  return {key,box,onlyV198,opposed,remaining:onlyV198-opposed.at(-1),
    peers:peers.sort((a,b)=>b.area-a.area)};
}

export function summarizeOpposed(rows,brushes) {
  const ops = new Map(brushes.map(({ref,operation})=>[ref,operation]));
  const operation = key=>{
    const op = ops.get(Number(key.split('/')[0]));
    if (!op) throw Error('Missing operation for '+key);
    return op;
  };
  const byOperation = {};
  for (const r of rows) {
    r.operation = operation(r.key);
    const group = byOperation[r.operation] ??= {onlyV198:0,opposed:0,
      largePeers:0,sameOperation:0,zero:0,open:0,ambiguous:0};
    group.onlyV198+=r.onlyV198;
    group.opposed+=r.opposed.at(-1);
    for (const peer of r.peers) {
      peer.operation = operation(peer.peer);
      if (peer.area<1) continue;
      group.largePeers++;
      if (peer.operation===r.operation) group.sameOperation++;
      const s = peer.sample;
      if (s?.stable && s.hits.every(h=>h.zone===0 && h.leaf===-1)) group.zero++;
      else if (s?.stable && s.hits.every(h=>h.zone>0 && h.leaf>=0)) group.open++;
      else group.ambiguous++;
    }
  }
  const sum = f=>rows.reduce((s,r)=>s+f(r),0);
  return {widthsMM,byOperation,onlyV198:sum(r=>r.onlyV198),opposed:widthsMM.map((_,i)=>sum(r=>r.opposed[i])),
    remaining:sum(r=>r.remaining),rows:rows.sort((a,b)=>b.onlyV198-a.onlyV198)};
}
