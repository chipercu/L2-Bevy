// Private Model400 evidence only. Unreferenced slots are never render input.
import {writeFileSync} from 'node:fs';
import {pathToFileURL} from 'node:url';
import {coordinateMethods} from './bsp-coordinate-audit.mjs';
import {boundaryIssue} from './bsp-direct-geometry.mjs';
import {validateTree} from './bsp-model400.mjs';
import {axisPlanes,checkedLevel} from './bsp-v209.mjs';

const sub = (a,b)=>a.map((x,i)=>x-b[i]);
const dot = (a,b)=>a.reduce((s,x,i)=>s+x*b[i],0);

// Tile [start,end) with one ordered subsequence per intervening node.
// At a shared end offset all paths have identical possible continuations.
// Retain only node intervals agreed upon by every path reaching that offset.
export function tileGap(pool,start,end,polygons) {
  let states = new Map([[start,[]]]);
  for (const {ids} of polygons) {
    const next = new Map();
    for (const [i,trail] of states) {
      let k = -1;
      for (let j=i;j<end && j-i<ids.length;j++) {
        k = ids.indexOf(pool[j],k+1);
        if (k<0) break;
        if (j-i<2) continue;
        const prior = next.get(j+1), path = [...trail,[i,j+1]];
        if (prior) {
          for (const [n,range] of path.entries()) {
            if (!range || !prior[n] || range[0]!==prior[n][0] || range[1]!==prior[n][1])
              path[n] = null;
          }
        }
        next.set(j+1,path);
      }
    }
    states = next;
  }
  return states.get(end);
}

export function comparePrefix({nodes,positions,polygons,pool,second}) {
  const limit = pool.findIndex(id=>id<0 || id>=positions.length);
  if (limit!==10825 || nodes[0].first!==0) throw Error('Unexpected Model400 prefix');
  const ranges = nodes.map(()=>null), gaps = [];
  let previous = -1, start = 0, anchors = 0;
  for (const [id,{first,size}] of nodes.entries()) {
    const {ids} = polygons[id];
    if (new Set(ids).size!==size) throw Error('Repeated live index');
    if (first>=limit) continue;
    if (first<start || first+size>limit) throw Error('Unexpected anchor order');
    for (let j=start;j<first;j++) if (second[j]!==-1) throw Error('Unexpected gap tag');
    const from = previous+1;
    const plan = tileGap(pool,start,first,polygons.slice(from,id));
    if (!plan || plan.includes(null)) gaps.push({from,toExclusive:id,start,end:first,
      status:plan?'ambiguous':'unmatched'});
    plan?.forEach((range,k)=>{ranges[from+k]=range;});
    ranges[id] = [first,first+size];
    previous = id;
    start = first+size;
    anchors++;
  }
  const selected = ranges.filter(Boolean).length;
  return {ranges,limit,anchors,lastAnchor:previous,end:start,selected,
    inferred:selected-anchors,unresolved:previous+1-selected,tail:nodes.length-previous-1,gaps};
}

// A linear subsequence still has a closing edge. Include points prepended
// before the first retained vertex, and keep unconstrained t for reversals.
export function additions(live,short,positions) {
  const result = [];
  let i = live.indexOf(short[0]);
  if (i<0) throw Error('Missing start');
  for (const [k,a] of short.entries()) {
    const b = short[(k+1)%short.length], p = positions[a], u = sub(positions[b],p);
    const length2 = dot(u,u);
    if (!(length2>0)) throw Error('Zero length segment');
    let previous = 0;
    for (let steps=0;;steps++) {
      if (steps>=live.length) throw Error('Missing endpoint');
      i = (i+1)%live.length;
      const id = live[i];
      if (id===b) break;
      const w = sub(positions[id],p), t = dot(w,u)/length2;
      const nearest = u.map(x=>x*Math.max(0,Math.min(1,t)));
      result.push({id,a,b,t,ordered:t>previous && t<1,distanceUE:Math.hypot(...sub(w,nearest))});
      previous = t;
    }
  }
  return result;
}

export function crossing(a,b,plane) {
  const x = dot(a,plane)-plane[3], y = dot(b,plane)-plane[3];
  if (!(x*y<0)) return null;
  const t = x/(x-y);
  return a.map((v,i)=>Math.fround(v+t*(b[i]-v)));
}

export function branchPaths(nodes) {
  validateTree(nodes);
  const parent = [];
  for (const [id,n] of nodes.entries())
    n.links.forEach((child,side)=>{if (child>=0) parent[child]={id,side};});
  return nodes.map((_,id)=>{
    const path = [];
    while (parent[id]) {
      const entry = parent[id];
      if (entry.side<2) path.push(entry);
      id = entry.id;
    }
    return path;
  });
}

export function splitPaths(nodes) {
  return branchPaths(nodes).map(path=>path.map(entry=>entry.id));
}

// Match by exact position AND incidence on the same owner face in a node
// below the tested splitter. An intersection is a witness, not a build log.
function witnesses({positions,nodes,polygons},brushes,planes) {
  const lookup = new Map(positions.map((p,i)=>[p.join(),i]));
  if (lookup.size!==positions.length) throw Error('Duplicate positions');
  const paths = splitPaths(nodes), faces = new Map(), raw = new Set();
  const points = new Map(), corners = new Set(), cuts = new Set();
  for (const b of brushes) {
    const {location,prePivot} = b.sourceProperties;
    for (const [face,poly] of b.polygons.entries()) {
      const loop = poly.vertices.map(v=>v.map((x,i)=>
        coordinateMethods.subtractFirst(x,location[i],prePivot[i])));
      faces.set(b.ref+'/'+face,loop);
      for (const v of loop) {
        const id = lookup.get(v.join());
        if (id!==undefined) raw.add(id);
      }
    }
  }
  for (const [node,{ref,face,ids}] of polygons.entries()) {
    const loop = faces.get(ref+'/'+face);
    const probe = planes.find(p=>p.id===node);
    for (const id of ids) if (!points.has(id)) points.set(id,{id,sourceCorner:raw.has(id),corner:[],cut:[]});
    for (const [edge,a] of loop.entries()) {
      const id = lookup.get(a.join());
      if (ids.includes(id)) {
        corners.add(id);
        points.get(id).corner.push({node,edge});
      }
      const b = loop[(edge+1)%loop.length];
      for (const ancestor of paths[node]) {
        const hit = crossing(a,b,nodes[ancestor].p);
        if (!hit) continue;
        if (probe) {
          const delta = sub(hit,positions[probe.liveFirst]), distanceUE = Math.hypot(...delta);
          if (!probe.nearest || distanceUE<probe.nearest.distanceUE)
            probe.nearest = {ancestor,edge,delta,distanceUE};
        }
        const point = lookup.get(hit.join());
        if (!ids.includes(point)) continue;
        cuts.add(point);
        points.get(point).cut.push({node,edge,ancestor});
      }
    }
  }
  const rows = [...points.values()], other = rows.filter(p=>!p.sourceCorner);
  const counts = {live:rows.length,sourceCorners:rows.length-other.length,
    incidentCorners:corners.size,incidentCuts:cuts.size,nonCorners:other.length,
    nonCornerCuts:other.filter(p=>p.cut.length).length};
  return {points,counts};
}

export function inspectSplits({tree,brushes,report}=checkedLevel()) {
  const {nodes,polygons,positions,pool} = tree;
  const prefix = comparePrefix(tree);
  const loops = prefix.ranges.map(r=>r && pool.slice(...r));
  const retained = new Set(loops.flatMap(l=>l??[]));
  const original = axisPlanes(tree);
  const comparison = axisPlanes({...tree,polygons:polygons.map((p,i)=>({ids:loops[i]??p.ids}))});
  const exceptions = new Set(original.exceptions.map(e=>e.id));
  const remaining = new Set(comparison.exceptions.map(e=>e.id));
  const planes = [...new Set([...exceptions,...remaining])].map(id=>{
    const {ids,ref,face} = polygons[id], loop = loops[id];
    const p = nodes[id].p, axis = p.slice(0,3).findIndex(x=>Math.abs(x)===1);
    const brush = brushes.find(b=>b.ref===ref), {location,prePivot} = brush.sourceProperties;
    const source = brush.polygons[face].vertices.map(v=>
      coordinateMethods.subtractFirst(v[axis],location[axis],prePivot[axis]));
    return {id,ref,face,axis,coord:p[3]*p[axis],source,liveFirst:ids[0],prefixFirst:loop?.[0]??null,
      liveCoord:positions[ids[0]][axis],prefixCoord:loop?positions[loop[0]][axis]:null,
      liveMismatch:exceptions.has(id),prefixMismatch:loop?remaining.has(id):null,nearest:null};
  });
  const {points,counts} = witnesses(tree,brushes,planes);
  const added = [], issues = [];
  for (const [node,{ids}] of polygons.entries()) {
    const loop = loops[node];
    const check = v=>boundaryIssue(v.map(id=>positions[id]),nodes[node].p);
    const live = check(ids), shorter = loop?check(loop):null;
    if (live || shorter) issues.push({node,live,compared:!!loop,shorter});
    if (!loop || loop.length===ids.length) continue;
    for (const a of additions(ids,loop,positions)) {
      const w = points.get(a.id);
      added.push({node,...a,retainedElsewhere:retained.has(a.id),
        cutHere:w.cut.some(c=>c.node===node),cornerHere:w.corner.some(c=>c.node===node)});
    }
  }
  const distinct = [...new Set(added.map(a=>a.id))].map(id=>points.get(id));
  const summary = {occurrences:added.length,distinct:distinct.length,
    reused:distinct.filter(p=>retained.has(p.id)).length,
    sourceCorners:distinct.filter(p=>p.sourceCorner).length,
    nonCornerCuts:distinct.filter(p=>!p.sourceCorner && p.cut.length).length,
    cutHere:added.filter(a=>a.cutHere).length,cornerHere:added.filter(a=>a.cornerHere).length,
    outOfOrder:added.filter(a=>!a.ordered).length,
    within: [0,1/64,1/8,1/4].map(ue=>({ue,count:added.filter(a=>a.distanceUE<=ue).length})),
    maxUE:Math.max(...added.map(a=>a.distanceUE))};
  return {level:report.sha256,prefix,axisAligned:original.axisAligned,planes,issues,counts,
    summary,added,points:[...points.values()]};
}

if (process.argv[1] && import.meta.url===pathToFileURL(process.argv[1]).href) {
  const [file,...extra] = process.argv.slice(2);
  if (!file || extra.length) throw Error('Expected new private JSON path');
  const r = inspectSplits();
  writeFileSync(file,JSON.stringify(r,null,2),{flag:'wx'});
  console.log(r.counts,r.summary);
}
