// Private diagnostics. Never substitute a reconstructed segment for a live edge.
import {writeFileSync} from 'node:fs';
import {pathToFileURL} from 'node:url';
import {coordinateMethods} from './bsp-coordinate-audit.mjs';
import {boundaryConflicts} from './bsp-direct-geometry.mjs';
import {replay} from './bsp-history.mjs';
import {checkedLevel} from './bsp-v209.mjs';
import {branchPaths,crossing,inspectSplits} from './bsp-v210.mjs';

const sub = (a,b)=>a.map((x,i)=>x-b[i]);
const distance = (v,p)=>v.reduce((sum,x,i)=>sum+x*p[i],0)-p[3];
const owner = p=>p.ref+'/'+p.face;
const edgeKey = (a,b)=>Math.min(a,b)+'/'+Math.max(a,b);

// Paths are stored leaf first. Preserve points on the plane, introduce
// only strict crossings and round each new point before the next cut.
export function clipPath(loop,nodes,path) {
  const cuts = [];
  for (const {id,side} of path.slice().reverse()) {
    const {p} = nodes[id], out = [];
    let count = 0;
    for (const [i,a] of loop.entries()) {
      if ((side?1:-1)*distance(a,p)>=0) out.push(a);
      const point = crossing(a,loop[(i+1)%loop.length],p);
      if (point) {
        out.push(point);
        count++;
      }
    }
    if (count) cuts.push({id,side,count});
    loop = out;
  }
  return {loop,cuts};
}

function clipAudit({tree,brushes},paths,previous) {
  const sources = new Map(brushes.map(b=>[b.ref,b]));
  const {positions,nodes,polygons} = tree;
  const matched = new Set(), focus = [], byNode = [];
  for (const [node,poly] of polygons.entries()) {
    const brush = sources.get(poly.ref), {prePivot,location} = brush.sourceProperties;
    const loop = brush.polygons[poly.face].vertices.map(v=>v.map((x,i)=>
      coordinateMethods.subtractFirst(x,location[i],prePivot[i])));
    const result = clipPath(loop,nodes,paths[node]);
    if (new Set(result.loop.map(p=>p.join())).size<3) throw Error('Degenerate clipped loop');
    const hits = poly.ids.filter(id=>result.loop.some(p=>p.every((x,i)=>x===positions[id][i])));
    byNode.push(hits);
    for (const id of hits) matched.add(id);
    if (poly.ids.includes(1281)) focus.push({node,owner:owner(poly),hits,...result});
  }
  const nonCorners = previous.points.filter(p=>!p.sourceCorner && matched.has(p.id));
  return {matched:matched.size,nonCorners:nonCorners.length,
    additional:nonCorners.filter(p=>!p.cut.length).map(p=>p.id),focus,byNode};
}

function indexEdges(polygons,loops) {
  const edges = new Map();
  for (const [node,loop] of loops.entries()) {
    if (!loop) continue;
    for (const [i,a] of loop.entries()) {
      const b = loop[(i+1)%loop.length], k = edgeKey(a,b);
      if (!edges.has(k)) edges.set(k,[]);
      edges.get(k).push({node,owner:owner(polygons[node]),a,b});
    }
  }
  return edges;
}

// Look for two different faces sharing a reversed edge on each side of
// the same ancestor. Do not select neighbours by the quality of the fit.
export function sharedCuts(edges,positions,nodes,paths) {
  const groups = new Map();
  for (const rows of edges.values()) {
    if (rows.length!==2) continue;
    let [u,v] = rows;
    if (u.a!==v.b || u.b!==v.a || u.owner===v.owner) continue;
    if (u.owner>v.owner) [u,v]=[v,u];
    const partners = new Map(paths[v.node].map(e=>[e.id,e.side]));
    for (const {id,side} of paths[u.node]) {
      if (partners.get(id)!==side) continue;
      for (const [point,other] of [[u.a,u.b],[u.b,u.a]]) {
        if ((side?1:-1)*distance(positions[other],nodes[id].p)<=0) continue;
        const owners = [u.owner,v.owner], k = [id,point,...owners].join(':');
        if (!groups.has(k)) groups.set(k,{id,point,owners,branches:[[],[]]});
        groups.get(k).branches[side].push({nodes:[u.node,v.node],other,start:point===u.a});
      }
    }
  }
  const rows = [];
  for (const {id,point,owners,branches} of groups.values()) {
    if (branches.some(b=>b.length!==1)) continue;
    const [[back],[front]] = branches;
    if (back.start===front.start) continue;
    const a = positions[back.other], b = positions[front.other], p = nodes[id].p;
    const hit = crossing(a,b,p), x = distance(a,p), y = distance(b,p);
    const unrounded = a.map((v,i)=>v+x/(x-y)*(b[i]-v));
    const delta = sub(hit,positions[point]);
    rows.push({ancestor:id,point,owners,back,front,unrounded,hit,delta,exact:delta.every(x=>x===0)});
  }
  return {tested:rows.length,exact:rows.filter(r=>r.exact).length,rows};
}

// Collinear neighbours may partition a long segment differently. Use the
// largest component as the parameter axis and require exact 3D collinearity.
export function overlap(a,b,c,d) {
  const u = sub(b,a), abs = u.map(Math.abs), k = abs.indexOf(Math.max(...abs));
  if (!u[k]) throw Error('Zero length edge');
  const offsets = [sub(c,a),sub(d,a)];
  if (offsets.some(v=>u.some((x,i)=>x*v[k]!==u[k]*v[i]))) return null;
  const [s,t] = offsets.map(v=>v[k]/u[k]);
  const start = Math.max(0,Math.min(s,t)), end = Math.min(1,Math.max(s,t));
  return start<end?{start,end,reverse:s>t}:null;
}

function conflicts(tree,previous,short,liveEdges,shortEdges,byNode) {
  const {positions,nodes,polygons} = tree, all = [...liveEdges.values()].flat();
  return previous.issues.filter(r=>r.shorter).map(({node,shorter})=>{
    const ids = short[node], points = ids.map(id=>positions[id]);
    const pairs = [...boundaryConflicts(points,nodes[node].p)];
    if (pairs[0]?.issue!==shorter) throw Error('Unexpected boundary classification');
    const edges = ids.map((a,i)=>{
      const b = ids[(i+1)%ids.length], k = edgeKey(a,b);
      const others = index=>(index.get(k)??[]).filter(r=>r.node!==node);
      const partial = [];
      for (const row of all) {
        if (row.node===node || edgeKey(row.a,row.b)===k) continue;
        const hit = overlap(positions[a],positions[b],positions[row.a],positions[row.b]);
        if (hit) partial.push({...row,...hit});
      }
      return {a,b,live:others(liveEdges),short:others(shortEdges),partial};
    });
    return {node,owner:owner(polygons[node]),shorter,pairs,edges,clipHits:byNode[node],
      unchanged:ids.length===polygons[node].ids.length};
  });
}

// Cross-section of the verified V198 triangles. Require identical endpoints
// in opposite order on both owners, with no rounding before intersection.
export function replaySection(mesh,owners,plane,point) {
  const rows = owners.map(key=>mesh.get(key).flatMap(tri=>{
    const world = tri.map(([x,y,z])=>[100*x-81920,100*z+147456,100*y]);
    return world.map((a,i)=>({a,b:world[(i+1)%3]}));
  }));
  const matches = [];
  for (const {a,b} of rows[0]) {
    const x = distance(a,plane), y = distance(b,plane);
    if (!(x*y<0)) continue;
    for (const r of rows[1]) {
      if (!a.every((v,i)=>v===r.b[i] && b[i]===r.a[i])) continue;
      const hit = a.map((v,i)=>v+x/(x-y)*(b[i]-v));
      matches.push({a,b,hit,deltaUE:sub(hit,point)});
    }
  }
  if (matches.length!==1) throw Error('Expected one shared V198 crossing');
  return matches[0];
}

export function inspectEdges(preview) {
  const input = checkedLevel(), previous = inspectSplits(input);
  const {nodes,polygons,positions,pool} = input.tree;
  const paths = branchPaths(nodes);
  const {byNode,...clipped} = clipAudit(input,paths,previous);
  const short = previous.prefix.ranges.map(r=>r && pool.slice(...r));
  const liveEdges = indexEdges(polygons,polygons.map(p=>p.ids));
  const shortEdges = indexEdges(polygons,short);
  const live = sharedCuts(liveEdges,positions,nodes,paths);
  const reduced = sharedCuts(shortEdges,positions,nodes,paths);
  const owners = ['165/4','265/0'];
  const section = replaySection(replay(preview,owners),owners,nodes[0].p,positions[1281]);
  const issues = conflicts(input.tree,previous,short,liveEdges,shortEdges,byNode);
  return {level:previous.level,clipped,live,reduced,section,issues};
}

if (process.argv[1] && import.meta.url===pathToFileURL(process.argv[1]).href) {
  const [file,preview,...extra] = process.argv.slice(2);
  if (!file || !preview || extra.length) throw Error('Expected new private JSON path and V198 preview directory');
  const r = inspectEdges(preview);
  writeFileSync(file,JSON.stringify(r,null,2),{flag:'wx'});
  console.log({additional:r.clipped.additional.length,live:r.live.tested,exact:r.live.exact,
    deltaUE:r.section.deltaUE,issues:r.issues.length});
}
