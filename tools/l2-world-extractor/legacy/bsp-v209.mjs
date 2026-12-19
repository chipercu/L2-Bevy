import {clientFile} from "../../../scripts/client-sources.mjs";
// Diagnostic only. Keep source corner occurrences, live node incidence and
// surface bases separate. No welding, no changes to the candidate transform.
import {bspFixture} from './bsp-research-path.mjs';
import {readFileSync,writeFileSync} from 'node:fs';
import {join} from 'node:path';
import {pathToFileURL} from 'node:url';
import {coordinateMethods} from './bsp-coordinate-audit.mjs';
import {boundaryIssue} from './bsp-direct-geometry.mjs';
import {auditLevel,parseLevel} from './bsp-t3d-audit.mjs';

const targetKeys = ['169/5','369/4','208/1','272/3','132/3','249/3','317/1'];
const methods = ['candidate','subtractFirst','roundedOffset'];
const xyz = p=>p.join(',');
const key = p=>p.ref+'/'+p.face;
const sub = (a,b)=>a.map((x,i)=>x-b[i]);
const distance = (a,b)=>Math.hypot(...sub(a,b));

function place(b,v,method) {
  const {location,prePivot} = b.sourceProperties;
  return v.map((x,i)=>coordinateMethods[method](x,location[i],prePivot[i]));
}

// The standalone UCC Model export contains one Brush block without an Actor.
export function checkModel(text,model,actor) {
  const block = text.trim();
  if (!/^Model\d+$/.test(model) || block.split(/\r?\n/)[0]!=='Begin Brush Name='+model ||
      !block.endsWith('End Brush')) throw Error('Unexpected model header '+model);
  const list = parseLevel('Begin Map\nBegin Actor Class=Brush Name='+actor.name+
    '\n'+block+'\nEnd Actor\nEnd Map');
  if (list.length!==1 || JSON.stringify(list[0].polygons)!==JSON.stringify(actor.polygons))
    throw Error('Model polygons differ from Level export '+model);
}

function sources(brushes,actors,models) {
  const corners = [], byKey = new Map();
  for (const [i,b] of brushes.entries()) {
    const actor = actors[i], unique = new Map();
    if (models) {
      const model = /^Model'17_22\.(Model\d+)'$/.exec(actor.fields.Brush)?.[1];
      if (!model) throw Error('Missing brush model');
      checkModel(readFileSync(join(models,model+'.t3d'),'latin1'),model,actor);
    }
    for (const [face,poly] of b.polygons.entries()) {
      const k = b.ref+'/'+face;
      const loop = poly.vertices.map(v=>{
        const id = xyz(v);
        if (!unique.has(id)) {
          const rounded = Object.fromEntries(methods.map(m=>[m,place(b,v,m)]));
          unique.set(id,{ref:b.ref,raw:v,rounded,faces:[]});
        }
        const corner = unique.get(id);
        corner.faces.push(k);
        return corner;
      });
      byKey.set(k,{b,loop,editor:actor.polygons[face].vertices});
    }
    corners.push(...unique.values());
  }
  return {corners,byKey};
}

function indexModel({positions,polygons,surfaces}) {
  const owners = positions.map(()=>new Set()), edges = new Map();
  const bases = new Set(surfaces.map(s=>s.base));
  const points = new Map(positions.map((v,i)=>[xyz(v),i]));
  if (points.size!==positions.length) throw Error('Ambiguous native coordinates');
  for (const [node,p] of polygons.entries()) {
    for (const [i,a] of p.ids.entries()) {
      owners[a].add(key(p));
      const b = p.ids[(i+1)%p.ids.length], k = Math.min(a,b)+'/'+Math.max(a,b);
      if (!edges.has(k)) edges.set(k,[]);
      edges.get(k).push({a,b,node,key:key(p),ref:p.ref});
    }
  }
  const live = owners.filter(o=>o.size).length;
  const baseOnly = owners.filter((o,i)=>!o.size && bases.has(i)).length;
  return {owners,edges,points,positions,counts:{points:points.size,live,baseOnly}};
}

function compareCorners(corners,{points,owners}) {
  const counts = {}, witnesses = [];
  for (const m of methods) counts[m] = {exact:0,live:0,incident:0};
  for (const {ref,raw,rounded,faces} of corners) {
    const matches = {};
    for (const m of methods) {
      const id = points.get(xyz(rounded[m]));
      matches[m] = id??null;
      if (id===undefined) continue;
      counts[m].exact++;
      if (owners[id].size) counts[m].live++;
      if (faces.some(f=>owners[id].has(f))) counts[m].incident++;
    }
    if (xyz(rounded.candidate)!==xyz(rounded.subtractFirst))
      witnesses.push({ref,faces,raw,rounded,matches});
  }
  return {total:corners.length,counts,witnesses};
}

// Require a single whole source edge per side. Never pick two corners
// independently and never use proximity alone to establish adjacency.
export function matchEdge(points,loops,radius) {
  const candidates = loops.map(loop=>{
    const matches = [];
    for (let i=0;i<loop.length;i++) {
      for (const step of [-1,1]) {
        const j = (i+step+loop.length)%loop.length;
        if (distance(loop[i],points[0])<=radius && distance(loop[j],points[1])<=radius)
          matches.push([i,j]);
      }
    }
    return matches;
  });
  if (candidates.some(c=>c.length!==1)) return null;
  const source = candidates.map(([pair],side)=>pair.map(i=>loops[side][i]));
  const choices = points.map((p,i)=>{
    const early = xyz(source[0][i])===xyz(p), late = xyz(source[1][i])===xyz(p);
    return early ? (late?'both':'early') : (late?'late':'neither');
  });
  return {choices,source};
}

function compareEdges({edges,positions},byKey,radius,method,origins) {
  let eligible = 0, matched = 0;
  const counts = {}, mixed = [];
  for (const [edge,rows] of edges) {
    if (rows.length!==2 || rows[0].a!==rows[1].b || rows[0].ref===rows[1].ref) continue;
    eligible++;
    const ids = edge.split('/').map(Number), points = ids.map(i=>positions[i]);
    const sides = rows.slice().sort((x,y)=>byKey.get(x.key).b.orderIndex-byKey.get(y.key).b.orderIndex);
    const loops = sides.map(s=>byKey.get(s.key).loop.map(c=>c.rounded[method]));
    const result = matchEdge(points,loops,radius);
    if (!result) continue;
    matched++;
    const label = result.choices.slice().sort().join('/');
    counts[label] = (counts[label]??0)+1;
    if (label==='early/late') mixed.push({ids,points,sides,...result,
      exactSources:points.map(p=>origins.get(xyz(p))??[])});
  }
  return {radius,method,eligible,matched,counts,mixed};
}

// Distance to the nearest live segment is only a negative control, not
// evidence that the segment is a replacement for the missing corner.
export function nearestSegment(p,{edges,positions}) {
  let best = Infinity;
  for (const rows of edges.values()) {
    const {a,b} = rows[0], u = positions[a], v = positions[b];
    const d = sub(v,u), w = sub(p,u);
    const dot = (x,y)=>x.reduce((s,t,i)=>s+t*y[i],0);
    const length2 = dot(d,d);
    if (!(length2>0)) throw Error('Degenerate edge');
    const t = Math.min(1,Math.max(0,dot(w,d)/length2));
    best = Math.min(best,distance(p,u.map((x,i)=>x+t*d[i])));
  }
  if (!Number.isFinite(best)) throw Error('No valid edges');
  return best;
}

function contact(k,{b,loop,editor},model,tree,origins) {
  const {positions,points,owners} = model;
  const {location,prePivot} = b.sourceProperties;
  const corners = loop.map(({raw,rounded,faces},i)=>{
    const placed = raw.map((x,j)=>x+(location[j]-prePivot[j]));
    const exact = Object.fromEntries(methods.map(m=>[m,points.get(xyz(rounded[m]))??null]));
    const anchors = [];
    for (const [id,p] of positions.entries()) {
      if (distance(p,rounded.subtractFirst)>0.125 || !faces.some(f=>owners[id].has(f))) continue;
      anchors.push({id,p,delta:sub(p,placed),owners:[...owners[id]],
        exactSources:origins.get(xyz(p))??[]});
    }
    const nearestEdgeUE = anchors.length ? undefined : nearestSegment(rounded.subtractFirst,model);
    return {raw,editor:editor[i],placed,rounded,exact,anchors,nearestEdgeUE};
  });
  const nodes = tree.polygons.flatMap((p,id)=>key(p)===k?[id]:[]);
  return {key:k,name:b.name,order:b.orderIndex,location,prePivot,nodes,corners};
}

// The minimum separation in the saved data is not a compiler tolerance.
export function closestLive({positions,owners},{polygons,nodes}) {
  const live = positions.map((_,i)=>i).filter(i=>owners[i].size)
    .sort((a,b)=>positions[a][0]-positions[b][0]);
  let minUE = Infinity;
  const pairs = [];
  for (const [i,a] of live.entries()) {
    for (let j=i+1;j<live.length;j++) {
      const b = live[j];
      if (positions[b][0]-positions[a][0]>minUE) break;
      const d = distance(positions[a],positions[b]);
      if (d<minUE) {
        minUE = d;
        pairs.length = 0;
      }
      if (d===minUE) pairs.push({a,b,uses:[]});
    }
  }
  if (!Number.isFinite(minUE) || minUE===0) throw Error('Invalid live point set');
  for (const [id,{ids}] of polygons.entries()) {
    for (const row of pairs) {
      if (!ids.includes(row.a) || !ids.includes(row.b)) continue;
      const issue = boundaryIssue(ids.map(i=>positions[i]),nodes[id].p);
      row.uses.push({id,issue});
    }
  }
  return {minUE,pairs};
}

export function axisPlanes({nodes,surfaces,polygons,positions}) {
  let axisAligned=0, varying=0, first=0, differentSurface=0;
  const examples = [], exceptions = [];
  for (const [id,n] of nodes.entries()) {
    const axis = n.p.slice(0,3).findIndex(x=>Math.abs(x)===1);
    if (axis<0 || n.p.slice(0,3).some((x,i)=>i!==axis && x!==0)) continue;
    const coords = polygons[id].ids.map(i=>positions[i][axis]);
    const node = n.p[3]*n.p[axis], s = surfaces[n.surface];
    axisAligned++;
    if (new Set(coords).size>1) varying++;
    const record = {id,key:key(s),axis,node,surfacePlane:s.p,ids:polygons[id].ids,coords};
    if (coords[0]===node) first++;
    else exceptions.push(record);
    if (n.p[3]!==s.p[3]) differentSurface++;
    if (targetKeys.includes(key(s)) && new Set(coords).size>1) examples.push(record);
  }
  return {axisAligned,varying,first,differentSurface,examples,exceptions};
}

export function checkedLevel() {
  let tree;
  const {actors,brushes,report} = auditLevel(clientFile("Maps/17_22.unr"),'bsp-v188-test2.bundle',
    bspFixture('v199/out/myLevel.t3d'),clientFile("System-ru/Engine.u"),bspFixture('v199/L2Editor/Engine.u'),
    t=>{tree=t;});
  if (report.sha256!=='093fa0ca9c1e00d0bcf83562fef3e0054696a8e5308827363a784e97b391ebe7' ||
      Object.keys(report.differences).length || report.words.mismatches.length)
    throw Error('Unexpected editor export');
  return {tree,actors,brushes,report};
}

export function inspectCorners(models) {
  const {tree,actors,brushes,report} = checkedLevel();
  const {corners,byKey} = sources(brushes,actors.filter(a=>a.type==='Brush'),models);
  const model = indexModel(tree);
  const origins = new Map();
  for (const m of methods) {
    const lookup = new Map();
    for (const {ref,rounded,faces} of corners) {
      const p = xyz(rounded[m]);
      if (!lookup.has(p)) lookup.set(p,[]);
      lookup.get(p).push({ref,faces});
    }
    origins.set(m,lookup);
  }
  const contacts = targetKeys.map(k=>contact(k,byKey.get(k),model,tree,origins.get('subtractFirst')));
  const links = [];
  for (const [edge,rows] of model.edges) {
    const refs = new Set(rows.map(r=>r.ref));
    if ([[169,369],[208,272],[132,249],[132,317],[249,317]].some(pair=>pair.every(ref=>refs.has(ref))))
      links.push({edge,rows});
  }
  const edges = methods.flatMap(m=>[0.02,0.04,0.125,0.25].map(d=>compareEdges(model,byKey,d,m,origins.get(m))));
  return {editor:{level:report.sha256,brushes:brushes.length,polygons:report.polygons,
    vertices:report.vertices,models:models?brushes.length:null},points:model.counts,
    corners:compareCorners(corners,model),contacts,links,edges,closest:closestLive(model,tree),
    planes:axisPlanes(tree)};
}

if (process.argv[1] && import.meta.url===pathToFileURL(process.argv[1]).href) {
  const [file,models,...extra] = process.argv.slice(2);
  if (!file || extra.length) throw Error('Expected new private JSON path and optional UCC Model directory');
  const r = inspectCorners(models);
  writeFileSync(file,JSON.stringify(r,null,2),{flag:'wx'});
  console.log(r.editor,r.points,r.corners.counts);
}
