// Specific to the checked Model400 and candidate overlay from bsp-coordinate-audit.
import {coverage} from './bsp-coverage.mjs';
import {locate} from './bsp-zone-audit.mjs';

const bounds = points => [Math.min, Math.max].map(fn =>
  [0,1,2].map(k => fn(...points.map(p => p[k]))));
const corners = points => JSON.stringify(points.map(p=>p.join(',')).sort());

export function isolatedRegion(tree,editable,candidate,roles,faces) {
  const sources = new Map();
  const steps = [];
  for (const b of editable.brushes) {
    const op = candidate.brushes[b.orderIndex];
    if (b.ref!==op.ref || op.affine.slice(0,9).join()!=='1,0,0,0,1,0,0,0,1')
      throw Error('Expected audited translation');
    const loops = b.polygons.map(p=>p.vertices.map(v=>v.map((x,k)=>x+op.affine[9+k])));
    const box = bounds(loops.flat());
    sources.set(b.ref,loops);
    if (b.ref===125 || box[1][2]>16384)
      steps.push({ref:b.ref,order:b.orderIndex,role:roles.get(b.ref),operation:op.operation,box});
  }
  const remaining = new Map();
  const internal = [];
  for (const ref of [170,222]) {
    for (const [face,loop] of sources.get(ref).entries()) {
      const key = corners(loop);
      if (remaining.has(key)) {
        internal.push(remaining.get(key),[ref,face]);
        remaining.delete(key);
      } else remaining.set(key,[ref,face]);
    }
  }
  if (internal.length!==2 || remaining.size!==10) throw Error('Unexpected shared face');
  const exterior = [];
  for (const [i,p] of tree.polygons.entries()) {
    if (p.ref!==170 && p.ref!==222) continue;
    const key = corners(p.ids.map(j=>tree.positions[j]));
    const owner = remaining.get(key);
    if (!owner || owner[0]!==p.ref || owner[1]!==p.face) throw Error('Unexpected Model400 corner or owner');
    remaining.delete(key);
    exterior.push({owner,node:i,zones:tree.nodes[i].pair});
  }
  if (remaining.size) throw Error('Missing exterior');
  const box = bounds([170,222].flatMap(r=>sources.get(r).flat()));
  const [[x,y,lo],[u,v,hi]] = box;
  const samples = [lo-1,24340,24500,hi+1].map(z=>{
    const point = [(x+u)/2,(y+v)/2,z];
    return {point,...locate(tree.nodes,point,true)};
  });
  // All V198 vertices tested in the original UE frame. A triangle with
  // all vertices below the box cannot cover any of its faces.
  const high = new Map();
  for (const {ref,v} of faces.values()) {
    for (const triangle of v) {
      const points = triangle.map(([a,b,c])=>[a,c,b].map((n,k)=>n*100+candidate.origin[k]));
      if (points.every(p=>p[2]<lo)) continue;
      if (!high.has(ref)) high.set(ref,[]);
      high.get(ref).push(...points);
    }
  }
  const highTriangles = [...high].map(([ref,points])=>({
    ref,box:bounds(points),triangles:points.length/3,
    strictlyInside:points.every(p=>p.every((n,k)=>box[0][k]<n && n<box[1][k])),
  }));
  return {steps,internal,exterior,box,samples,highTriangles};
}

const footprint = tris => tris.map(tri=>tri.map(([x,,z])=>[x,z]));
export function layerOverlap(base,others) {
  const a = footprint(base.v), b = footprint(others);
  const overlap = coverage(a,b).common;
  const original = coverage(footprint(base.z),b);
  const union = coverage(footprint(base.z),[...a,...b]);
  const heights = tris => [...new Set(tris.flat().map(p=>p[1]))];
  return {baseY:heights(base.v),otherY:heights(others),overlap,original,union};
}
