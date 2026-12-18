// Private diagnostic. Geometry is compared after decoding, before rendering.
import {readFileSync,writeFileSync} from 'node:fs';
import {join} from 'node:path';
import {pathToFileURL} from 'node:url';
import {readReplayMesh} from './bsp-history.mjs';
import {extract} from './bsp-direct.mjs';

const sub = (a,b)=>a.map((v,i)=>v-b[i]);
const dot = (a,b)=>a.reduce((s,x,i)=>s+x*b[i],0n);
const cross = ([x,y,z],[u,v,w])=>[y*w-z*v,z*u-x*w,x*v-y*u];
const normal = ([a,b,c])=>cross(sub(b,a),sub(c,a));
const zero = n=>n.every(x=>x===0n);
const key = (a,b)=>a<b?a+'/'+b:b+'/'+a;
const f32 = Math.fround;
const pair = x=>f32(x)+f32(x-f32(x));

// Dyadic inputs. Move each triple to its own integer grid. Independent
// positive scaling factors preserve the signs of normal dot products.
function grid(tri) {
  let scale = 1;
  for (const p of tri) for (const x of p) {
    if (!Number.isFinite(x)) throw Error('Nonfinite coordinate');
    while (!Number.isInteger(x*scale)) {
      scale*=2;
      if (!Number.isFinite(scale) || !Number.isFinite(x*scale)) throw Error('Grid overflow');
    }
  }
  return tri.map(p=>p.map(x=>BigInt(x*scale)));
}

export function classifyTriangle(before,after) {
  const n = normal(grid(before));
  if (zero(n)) throw Error('Invalid reference triangle');
  const tri = grid(after), m = normal(tri);
  if (zero(m)) return new Set(tri.map(p=>p.join())).size<3?'coincident':'collinear';
  const d = dot(n,m);
  return d===0n?'orthogonal':d<0n?'reversed':'same';
}

function indexedEdges(triangles) {
  const edges = new Map();
  for (const [id,t] of triangles.entries()) for (let i=0;i<3;i++) {
    const a = t[i], b = t[(i+1)%3], k = key(a,b);
    if (!edges.has(k)) edges.set(k,[]);
    edges.get(k).push({a,b,id,third:t[(i+2)%3]});
  }
  return edges;
}

function grouped(points,edges) {
  const positions = new Map(), groups = new Map();
  const ids = points.map(p=>{
    const k = p.join();
    if (!positions.has(k)) positions.set(k,positions.size);
    return positions.get(k);
  });
  let zeroEdges = 0;
  for (const [{a,b}] of edges.values()) {
    if (ids[a]===ids[b]) {zeroEdges++;continue;}
    const k = key(ids[a],ids[b]);
    if (!groups.has(k)) groups.set(k,[]);
    groups.get(k).push(key(a,b));
  }
  const shared = [...groups.values()].filter(g=>g.length>1);
  return {positions:positions.size,zeroEdges,shared};
}

export function measureMesh(points,triangles,convert) {
  const converted = points.map(p=>p.map(x=>convert(x)));
  const counts = {coincident:0,collinear:0,reversed:0,orthogonal:0,same:0};
  const defects = [];
  for (const [id,t] of triangles.entries()) {
    const result = classifyTriangle(t.map(i=>points[i]),t.map(i=>converted[i]));
    counts[result]++;
    if (result!=='same') defects.push({id,result});
  }
  const edges = indexedEdges(triangles);
  const {positions,zeroEdges,shared} = grouped(converted,edges);
  return {counts,positions,zeroEdges,sharedGroups:shared.length,defects};
}

// All four triangles of each contact follow from matching exact positions
// across separate pairs of index edges. Do not merge the index pairs.
export function contacts(points,triangles) {
  const edges = indexedEdges(triangles);
  for (const uses of edges.values()) {
    if (uses.length!==2 || uses[0].a!==uses[1].b || uses[0].b!==uses[1].a)
      throw Error('Invalid directed incidence');
  }
  const {zeroEdges,shared} = grouped(points,edges);
  if (zeroEdges) throw Error('Invalid reference edge');
  return shared.map(group=>{
    const hits = group.flatMap(k=>edges.get(k));
    if (hits.length!==4) throw Error('Expected two fans');
    const {a,b} = hits[0];
    const [left,right] = [points[a],points[b]].sort((p,q)=>p[0]-q[0]);
    if (left[1]!==right[1] || left[2]!==right[2]) throw Error('Non axial contact');
    return {left,right,group,hits};
  });
}

// Angles measure gaps between rays in the transverse section. Reject a
// collapsed ray before sorting and compare cyclic order by triangle ID.
export function section(points,contact,convert) {
  const [lo,y,z] = contact.left.map(convert), hi = convert(contact.right[0]);
  const rays = [], collapsed = [];
  if (!(hi>lo)) throw Error('Collapsed contact interval');
  for (const {id,a,b,third} of contact.hits) {
    const [,u,v] = points[third].map(convert);
    if (u===y && v===z) {collapsed.push(id);continue;}
    rays.push({id,forward:points[a][0]<points[b][0],angle:Math.atan2(v-z,u-y)});
  }
  rays.sort((a,b)=>a.angle-b.angle);
  const start = rays.findIndex(r=>r.id===Math.min(...rays.map(s=>s.id)));
  const order = [...rays.slice(start),...rays.slice(0,start)].map(r=>r.id);
  const alternating = !collapsed.length && rays.every((r,i)=>r.forward!==rays[(i+1)%rays.length].forward);
  const minAngle = collapsed.length?null:Math.min(...rays.map((r,i)=>
    (i+1===rays.length?rays[0].angle+2*Math.PI:rays[i+1].angle)-r.angle));
  return {lengthMM:(hi-lo)*1000,collapsed,order,alternating,minAngle};
}

// Inspect source boundaries, including any third-party owner. Triangulation
// diagonals and the rejected-loop fallback are deliberately excluded.
export function originalEdges(report,{left,right},convert) {
  const [lo,y,z] = left.map(convert), hi = convert(right[0]);
  const matches = [];
  for (const n of report.nodes) {
    const s = report.surfaces[n.surface];
    const ps = n.ids.map(i=>report.positions[i].map((x,k)=>convert((x-report.origin[k])/100)));
    for (const [j,a] of ps.entries()) {
      const b = ps[(j+1)%ps.length];
      if (a[2]!==y || b[2]!==y || a[1]!==z || b[1]!==z) continue;
      const l = Math.max(lo,Math.min(a[0],b[0])), h = Math.min(hi,Math.max(a[0],b[0]));
      if (h>l) matches.push({node:n.id,owner:s.ref+'/'+s.face,full:l===lo && h===hi,
        forward:a[0]<b[0],lengthMM:(h-l)*1000});
    }
  }
  return matches;
}

function directMesh() {
  const triangles = [], nodes = [], draws = new Map();
  const {report} = extract('17_22',(id,indices)=>draws.set(id,indices));
  for (const n of report.nodes) {
    const indices = draws.get(n.id);
    if (!indices) continue;
    for (let i=0;i<indices.length;i+=3) {
      triangles.push(indices.slice(i,i+3).map(j=>n.ids[j]));
      nodes.push(n.id);
    }
  }
  const points = report.positions.map(p=>{
    const [x,y,z] = p.map((x,k)=>(x-report.origin[k])/100);
    return [x,z,y];
  });
  const result = measureMesh(points,triangles,f32);
  return {report,direct:{...result,excluded:report.nodes.length-draws.size,
    defects:result.defects.map(d=>({...d,node:nodes[d.id]}))}};
}

export function inspectPrecision(dir) {
  const bytes = readFileSync(join(dir,'compile.log'));
  const log = bytes.toString(bytes[0]===255?'utf16le':'utf8');
  if (!log.trimEnd().endsWith('Error: "contact collision precision loss"') ||
      !log.includes('V35 contact audit: paired half edges 9548, contact edges 3,') ||
      !log.includes('V41 f32 collision precision: collapsed triangles 294') ||
      !log.includes('V190 f32 orientation: reversed or orthogonal triangles 11'))
    throw Error('Unexpected strict result');
  const {positions,indices,owners} = readReplayMesh(join(dir,'visual-preview'));
  const points = Array.from({length:positions.length/3},(_,i)=>Array.from(positions.slice(3*i,3*i+3)));
  const triangles = owners.map((_,i)=>Array.from(indices.slice(3*i,3*i+3)));
  const {report,direct} = directMesh();
  const reference = contacts(points,triangles);
  const modes = {canonical:Number,single:f32,split:pair};
  const results = {};
  for (const [name,convert] of Object.entries(modes)) {
    const result = measureMesh(points,triangles,convert);
    results[name] = {...result,defects:result.defects.map(d=>({...d,owner:owners[d.id]}))};
  }
  const rows = reference.map(c=>({
    left:c.left,right:c.right,indexPairs:c.group,
    hits:c.hits.map(({id,a,b})=>({id,owner:owners[id],edge:[a,b]})),
    sections:Object.fromEntries(Object.entries(modes).map(([name,f])=>[name,section(points,c,f)])),
    original:originalEdges(report,c,Number),originalF32:originalEdges(report,c,f32),
  }));
  return {vertices:points.length,triangles:triangles.length,results,contacts:rows,direct};
}

if (process.argv[1] && import.meta.url===pathToFileURL(process.argv[1]).href) {
  const [dir,file,...extra] = process.argv.slice(2);
  if (!file || extra.length) throw Error('Expected V198 diagnostic directory and new report path');
  const result = inspectPrecision(dir);
  writeFileSync(file,JSON.stringify(result,null,2),{flag:'wx'});
  for (const [name,{defects,...stats}] of Object.entries({...result.results,direct:result.direct}))
    console.log(name,stats);
  console.log('contacts',result.contacts.length);
}
