// 17_22 only. Audit shared side edges and the heights of the V214 cutouts.
// The private output contains alternatives, never input for the runtime.
import {writeFileSync} from 'node:fs';
import {join} from 'node:path';
import {pathToFileURL} from 'node:url';
import {origin} from './bsp-direct-geometry.mjs';
import {checkedLevel} from './bsp-v209.mjs';
import {branchPaths,comparePrefix,crossing} from './bsp-v210.mjs';
import {inspectCoverage} from './bsp-v212.mjs';
import {inspectTrace} from './bsp-v214.mjs';
import {indexEdges,inspectContours} from './bsp-v215-contours.mjs';

const key = p=>p.ref+'/'+p.face;
const edge = (a,b)=>Math.min(a,b)+'/'+Math.max(a,b);
const equal = (a,b)=>a.every((x,i)=>x===b[i]);

// Find the wall in the original brush by the entire shared source edge.
// No assumption about ordering of faces or which side owns a corner.
export function wallKeys(brush,face) {
  const loop = brush.polygons[face].vertices;
  return loop.map((a,i)=>{
    const b = loop[(i+1)%loop.length], matches = [];
    for (const [j,{vertices}] of brush.polygons.entries()) {
      if (j===face) continue;
      if (vertices.some((p,k)=>equal(p,b) && equal(vertices[(k+1)%vertices.length],a)))
        matches.push(brush.ref+'/'+j);
    }
    if (matches.length!==1) throw Error('Expected unique reversed brush edge');
    return matches[0];
  });
}

// Split the projected rectangles at all saved vertices along each side.
// Shared sides of adjacent rectangles cancel before comparing to the base.
export function outline(rectangles,points,allowed) {
  const segments = new Map(), spans = [], hidden = [];
  const vertices = [...allowed];
  for (const {owner,ids,walls} of rectangles) {
    for (const [i,a] of ids.entries()) {
      const b = ids[(i+1)%ids.length], p = points[a], q = points[b];
      const axis = p[0]===q[0]?1:0, fixed = 1-axis;
      if (p[fixed]!==q[fixed] || p[axis]===q[axis]) throw Error('Non-axial side');
      const line = vertices.filter(id=>{
        const v = points[id];
        return v[fixed]===p[fixed] && (v[axis]-p[axis])*(v[axis]-q[axis])<=0;
      }).sort((x,y)=>(points[x][axis]-points[y][axis])*Math.sign(q[axis]-p[axis]));
      if (line[0]!==a || line.at(-1)!==b) throw Error('Missing endpoint');
      spans.push({owner,wall:walls[i],a,b,line});
      for (let j=1;j<line.length;j++) {
        const u=line[j-1], v=line[j], k=edge(u,v);
        if (points[u][axis]===points[v][axis]) throw Error('Ambiguous projected point');
        if (!segments.has(k)) segments.set(k,[]);
        segments.get(k).push({owner,wall:walls[i],a:u,b:v});
      }
    }
  }
  const visible = [];
  for (const list of segments.values()) {
    if (list.length===1) visible.push(list[0]);
    else if (list.length===2 && list[0].a===list[1].b && list[0].owner!==list[1].owner)
      hidden.push(list);
    else throw Error('Ambiguous shared side');
  }
  return {visible,hidden,spans};
}

// Require matching indices and owner, with opposite direction. A matching
// XY projection alone would miss the retraced edge of node 2151.
export function checkSides(visible,edges,base) {
  return visible.map(({a,b,owner,wall})=>{
    const list = edges.get(edge(a,b))??[];
    const side = list.filter(r=>r.owner===wall);
    const floor = list.filter(r=>r.owner===base);
    const paired = list.length===2 && floor.length===1 && side.length===1 &&
      floor[0].a===a && side[0].a===b;
    return {a,b,owner,wall,paired,list};
  });
}

function incidence(tree,edges) {
  return new Map([...edges].map(([k,rows])=>[k,rows.map(r=>({...r,owner:key(tree.polygons[r.id])}))]));
}

export function interpolate(a,b,p,plane) {
  const hit = crossing(a,b,plane);
  if (!hit || a[1]===b[1]) throw Error('Expected strict Y crossing');
  const z = (u,v,q)=>u[2]+(v[2]-u[2])*((q[1]-u[1])/(v[1]-u[1]));
  const local = v=>v.map((x,i)=>Math.fround((x-origin[i])/100));
  return {exact:equal(hit,p),deltaZ:hit[2]-p[2],unroundedMM:10*(z(a,b,p)-p[2]),
    localDeltaMM:1000*(Math.fround(z(local(a),local(b),local(p)))-local(p)[2])};
}

// Opposite branches of the same Y splitter, consistent cyclic direction
// and the same owner on both sides. Do not fit a plane from the test point.
function witnesses(point,loops,tree,paths) {
  const {positions,nodes,polygons} = tree, p = positions[point], candidates = [];
  for (const [id,ids] of loops.entries()) {
    if (!ids?.includes(point)) continue;
    const i = ids.indexOf(point);
    for (const step of [-1,1]) {
      const other = ids[(i+step+ids.length)%ids.length], v = positions[other];
      if (v[0]!==p[0] || v[1]===p[1]) continue;
      for (const {id:ancestor,side} of paths[id]) {
        const plane = nodes[ancestor].p;
        if (plane[0] || plane[2] || Math.abs(plane[1])!==1 || plane[1]*p[1]!==plane[3]) continue;
        if ((side?1:-1)*(plane[1]*v[1]-plane[3])<=0) continue;
        candidates.push({id,owner:key(polygons[id]),other,ancestor,side,step});
      }
    }
  }
  const rows = [];
  for (const a of candidates) for (const b of candidates) {
    if (a.side!==0 || b.side!==1 || a.step===b.step || a.ancestor!==b.ancestor || a.owner!==b.owner) continue;
    const plane = nodes[a.ancestor].p;
    rows.push({owner:a.owner,nodes:[a.id,b.id],ancestor:a.ancestor,endpoints:[a.other,b.other],
      ...interpolate(positions[a.other],positions[b.other],p,plane)});
  }
  return rows;
}

function heights(tree,faces,spans) {
  const {positions,nodes,polygons,pool} = tree, paths = branchPaths(nodes);
  const live = polygons.map(p=>p.ids);
  const short = comparePrefix(tree).ranges.map(r=>r && pool.slice(...r));
  const baseZ = faces[0].heights.rounded, topZ = faces[1].heights.rounded;
  if (faces.slice(1).some(f=>f.heights.rounded!==topZ)) throw Error('Different upper levels');
  const corners = new Set(spans.map(r=>r.a));
  const ids = new Set(spans.flatMap(r=>r.line));
  return [...ids].map(id=>{
    const p = positions[id], z = p[2];
    const level = z===baseZ?'base':z===topZ?'upper':'intermediate';
    // Negative control: would merely encountering a horizontal ancestor
    // at the base height on a side path predict the saved endpoint height?
    const walls = new Set(spans.filter(s=>s.line.includes(id)).map(s=>s.wall));
    const basePlanes = new Set();
    for (const [node,poly] of polygons.entries()) {
      if (!walls.has(key(poly)) || !poly.ids.includes(id)) continue;
      for (const {id:j} of paths[node]) {
        const plane = nodes[j].p;
        if (!plane[0] && !plane[1] && Math.abs(plane[2])===1 && plane[2]*plane[3]===baseZ)
          basePlanes.add(j);
      }
    }
    const row = {id,z,level,corner:corners.has(id),basePlanes:[...basePlanes]};
    if (level!=='intermediate') return row;
    const active = witnesses(id,live,tree,paths), prefix = witnesses(id,short,tree,paths);
    const full = [];
    for (const {owner,a,b,line} of spans) {
      if (!line.includes(id) || a===id || b===id) continue;
      for (const ancestor of new Set(active.concat(prefix).map(w=>w.ancestor))) {
        full.push({ancestor,owner,endpoints:[a,b],
          ...interpolate(positions[a],positions[b],p,nodes[ancestor].p)});
      }
    }
    return {...row,active,prefix,full};
  });
}

export function inspectGeometry(dir) {
  const trace = inspectTrace(dir);
  if (!trace.projectionM2.roundedCutoutExact) throw Error('V214 footprint changed');
  const {tree,brushes} = checkedLevel();
  const audit = inspectCoverage(join(dir,'visual-preview'));
  const edges = indexEdges(tree), contours = inspectContours(tree,audit.rows,edges);
  const base = trace.faces[0].key;
  const allowed = new Set(tree.polygons.filter(p=>key(p)===base).flatMap(p=>p.ids));
  const rectangles = trace.faces.slice(1).map(f=>{
    const [ref,face] = f.key.split('/').map(Number);
    const walls = wallKeys(brushes.find(b=>b.ref===ref),face);
    const ids = f.corners.map(c=>{
      if (c.matches.length!==1) throw Error('Expected unique XY corner');
      return c.matches[0].id;
    });
    return {owner:f.key,walls,ids};
  });
  const {visible,hidden,spans} = outline(rectangles,tree.positions,allowed);
  const points = heights(tree,trace.faces,spans);
  const active = checkSides(visible,incidence(tree,edges),base);
  const alternatives = new Map(contours.results.filter(r=>contours.paired.includes(r.id))
    .map(r=>[r.id,r.hypotheses[0].ids]));
  const alternativeEdges = indexEdges(tree,alternatives);
  const hypothetical = checkSides(visible,incidence(tree,alternativeEdges),base);
  return {level:audit.level,base,spans,hidden,points,active,hypothetical,contours};
}

if (process.argv[1] && import.meta.url===pathToFileURL(process.argv[1]).href) {
  const [dir,file,...extra] = process.argv.slice(2);
  if (!file || extra.length) throw Error('Expected V214 trace directory and new private report path');
  const r = inspectGeometry(dir);
  writeFileSync(file,JSON.stringify(r,null,2),{flag:'wx'});
  console.log({points:r.points.length,paired:r.active.filter(e=>e.paired).length,
    projected:r.contours.paired,spatial:r.contours.spatial});
}
