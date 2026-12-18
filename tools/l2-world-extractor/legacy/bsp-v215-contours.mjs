// Offline hypotheses. No mutation of live vertex slots or of draw indices.
import {origin,triangulate} from './bsp-direct-geometry.mjs';
import {projectedLayers} from './bsp-v213.mjs';

const arcs = ids=>ids.map((a,i)=>[a,ids[(i+1)%ids.length]]);
const edge = (a,b)=>Math.min(a,b)+'/'+Math.max(a,b);
const sub = (a,b)=>a.map((x,i)=>x-b[i]);
const aligned = (u,v,k)=>u.every((x,i)=>x*v[k]===v[i]*u[k]);
const dominant = u=>u.map(Math.abs).indexOf(Math.max(...u.map(Math.abs)));
const local = p=>p.map((x,i)=>Math.fround((x-origin[i])/100));

// Compare directed boundaries after subdivision at every original vertex.
// A 2D backtrack is cancellable in 3D only if the heights also agree.
export function sameBoundary(points,left,right) {
  const balance = new Map();
  for (const [loops,sign] of [[left,1],[right,-1]]) {
    for (const loop of loops) for (const [a,b] of arcs(loop)) {
      const u = sub(points[b],points[a]), k = dominant(u);
      if (!u[k]) throw Error('Coincident endpoints');
      const ids = [a,b];
      for (const [i,p] of points.entries()) {
        const v = sub(p,points[a]);
        if (v[k]*u[k]>0 && Math.abs(v[k])<Math.abs(u[k]) && aligned(u,v,k)) ids.push(i);
      }
      ids.sort((i,j)=>(points[i][k]-points[j][k])*Math.sign(u[k]));
      for (let i=1;i<ids.length;i++) {
        const x = ids[i-1], y = ids[i], key = edge(x,y);
        balance.set(key,(balance.get(key)??0)+(x<y?sign:-sign));
      }
    }
  }
  return [...balance.values()].every(v=>v===0);
}

// Distinguish truly degenerate triangles from triangles seen edge-on.
// Use the UE axis order throughout, before the renderer's Y/Z swap.
export function classify(points,[a,b,c],normal) {
  const u = sub(points[b],points[a]), v = sub(points[c],points[a]);
  const cross = [0,1,2].map(i=>u[(i+1)%3]*v[(i+2)%3]-u[(i+2)%3]*v[(i+1)%3]);
  if (cross.every(x=>x===0)) return 'zero';
  const signed = cross.reduce((s,x,i)=>s+x*normal[i],0);
  return signed>0?'positive':signed<0?'negative':'edgeOn';
}

function originalLayouts(row,frames,normal) {
  const order = row.pointIds.map((_,i)=>i);
  const compatible = [], neverUsed = new Set(order);
  let edgeOn = 0, maxUsed = 0;
  for (const [id,layout] of row.choices.entries()) {
    const states = frames.map(points=>layout.map(t=>classify(points,t,normal)));
    if (states.some(s=>s.includes('negative'))) continue;
    if (states.some(s=>s.includes('edgeOn'))) {
      edgeOn++;
      continue;
    }
    if (states[0].join()!==states[1].join()) continue;
    const kept = layout.filter((_,i)=>states[0][i]==='positive');
    if (!kept.length || !frames.every(points=>sameBoundary(points,[order],kept))) continue;
    const used = new Set(kept.flat());
    for (const i of used) neverUsed.delete(i);
    maxUsed = Math.max(maxUsed,used.size);
    compatible.push(id);
  }
  return {edgeOn,compatible,maxUsed,neverUsed:compatible.length?[...neverUsed].map(i=>row.pointIds[i]):[]};
}

// Anchor the first point to avoid counting cyclic rotations twice.
function* cycles(prefix,remaining) {
  if (!remaining.length) yield prefix;
  for (const id of remaining)
    yield* cycles([...prefix,id],remaining.filter(j=>j!==id));
}

function geometry(ids,points,normal) {
  try {
    const {indices} = triangulate(ids.map(i=>points[i]),normal);
    if (!indices) return null;
    const tris = [];
    for (let i=0;i<indices.length;i+=3)
      tris.push([ids[indices[i]],ids[indices[i+2]],ids[indices[i+1]]]);
    return tris;
  } catch (e) {
    if (e.message==='No positive triangulation') return null;
    throw e;
  }
}

function coverageDelta(row,points,tris,metres=false) {
  const xy = p=>[p[row.u],row.sign*p[row.v]];
  const mesh = triangles=>triangles.map(t=>t.map(i=>xy(points[i])));
  const {masks:[a,b],area} = projectedLayers([
    {mesh:mesh(row.choices[row.source.fan]),metres},{mesh:mesh(tris),metres},
  ]);
  return {same:a===b,differenceM2:area(a^b)};
}

export function indexEdges({nodes,polygons,second},changed=new Map()) {
  const edges = new Map();
  for (const [id,polygon] of polygons.entries()) {
    const ids = changed.get(id)??polygon.ids;
    for (const [a,b] of arcs(ids)) {
      const slot = polygon.ids.indexOf(b), k = edge(a,b);
      const tag = hasArc(polygon.ids,a,b)?second[nodes[id].first+slot]:null;
      if (!edges.has(k)) edges.set(k,[]);
      edges.get(k).push({id,a,b,tag});
    }
  }
  return edges;
}

const hasArc = (ids,a,b)=>ids.includes(a) && ids[(ids.indexOf(a)+1)%ids.length]===b;

// Check the incoming-edge interpretation independently of candidate loops.
export function tagEvidence(edges) {
  const groups = new Map();
  let untagged = 0;
  for (const rows of edges.values()) for (const row of rows) {
    if (row.tag===-1) { untagged++; continue; }
    if (!Number.isInteger(row.tag) || row.tag<0) throw Error('Invalid live tag');
    if (!groups.has(row.tag)) groups.set(row.tag,[]);
    groups.get(row.tag).push(row);
  }
  let pairs = 0;
  for (const group of groups.values()) {
    if (group.length===2) pairs++;
    if (new Set(group.map(r=>edge(r.a,r.b))).size!==1 ||
        group.some(r=>!group.some(q=>q.a===r.b && q.b===r.a)))
      throw Error('Inconsistent tagged edge');
  }
  return {untagged,groups:groups.size,pairs};
}

export function inspectContours(tree,rows,edges) {
  const {nodes,positions,polygons,second} = tree;
  const results = rows.map(row=>{
    const {id,pointIds} = row, n = nodes[id], normal = n.p.slice(0,3);
    if (polygons[id].ids.join()!==pointIds.join()) throw Error('Unexpected point order');
    const points = pointIds.map(i=>positions[i]), frames = [points,points.map(local)];
    const original = originalLayouts(row,frames,normal);
    const order = points.map((_,i)=>i);
    // Treat every nonnegative second word as a constraint on the incoming
    // edge. This is a conservative diagnostic assumption, not UE2 semantics.
    const protectedEdges = arcs(order).filter(([a,b])=>second[n.first+b]>=0);
    let tested = 0, positive = 0;
    const hypotheses = [];
    for (const loop of cycles([0],order.slice(1))) {
      tested++;
      const tris = geometry(loop,points,normal);
      if (!tris) continue;
      positive++;
      if (!protectedEdges.every(([a,b])=>hasArc(loop,a,b))) continue;
      const ids = loop.map(i=>pointIds[i]);
      const changes = arcs(ids).filter(([a,b])=>!hasArc(pointIds,a,b)).map(([a,b])=>{
        const peers = (edges.get(edge(a,b))??[]).filter(r=>r.id!==id);
        const unique = peers.length===1 && peers[0].a===b && peers[0].tag===-1;
        return {a,b,peers,unique};
      });
      const source = coverageDelta(row,points,tris);
      const render = coverageDelta(row,frames[1],tris,true);
      const same3D = frames.map(p=>sameBoundary(p,[order],tris));
      const sameXY = frames.map(p=>sameBoundary(p.map(q=>[q[row.u],q[row.v]]),[order],tris));
      hypotheses.push({ids,tris:tris.map(t=>t.map(i=>pointIds[i])),changes,
        source,render,same3D,sameXY});
    }
    return {id,originalSize:pointIds.length,original,tested,positive,hypotheses};
  });

  // Evaluate all changes together. A changed edge must have one reversed
  // counterpart after the proposed changes, even if its peer was rejected.
  const candidates = new Map();
  for (const r of results) {
    if (r.hypotheses.length!==1) continue;
    const h = r.hypotheses[0];
    if (h.changes.length && h.changes.every(c=>c.unique) && h.source.same && h.render.same &&
        h.sameXY.every(Boolean)) candidates.set(r.id,h);
  }
  for (const [id,h] of candidates) for (const {a,b,peers} of h.changes) {
    const other = peers[0].id;
    if (candidates.has(other) && !hasArc(candidates.get(other).ids,b,a))
      throw Error('Conflicting hypotheses at '+id);
    for (const [j,h2] of candidates) if (j!==id && j!==other &&
        (hasArc(h2.ids,a,b) || hasArc(h2.ids,b,a))) throw Error('Additional incidence at '+id);
  }
  return {tags:tagEvidence(edges),results,paired:[...candidates.keys()],
    spatial:[...candidates].filter(([,h])=>h.same3D.every(Boolean)).map(([id])=>id)};
}
