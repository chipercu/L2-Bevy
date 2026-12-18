// Offline coverage hypotheses for the rejected Model400 nodes only.
import {createHash} from 'node:crypto';
import {readFileSync,writeFileSync} from 'node:fs';
import {pathToFileURL} from 'node:url';
import {extract} from './bsp-direct.mjs';
import {origin} from './bsp-direct-geometry.mjs';
import {replay} from './bsp-history.mjs';
import {verifySections} from './bsp-saved-sections.mjs';
import {checkedLevel} from './bsp-v209.mjs';

// Enumerate abstract interval splits, including geometrically invalid
// choices. Each triangle follows the original cyclic order.
export function layouts(size) {
  if (!Number.isInteger(size) || size<3 || size>7) throw Error('Unexpected loop size');
  function split(a,b) {
    if (a+1===b) return [[]];
    const out = [];
    for (let k=a+1;k<b;k++)
      for (const left of split(a,k))
        for (const right of split(k,b)) out.push([...left,...right,[a,k,b]]);
    return out;
  }
  return split(0,size-1);
}

const fraction = (n,d=1n)=>d<0n?[-n,-d]:[n,d];
const cmp = ([a,b],[c,d])=>a*d<b*c?-1:a*d>b*c?1:0;
const mid = ([a,b],[c,d])=>[a*d+b*c,2n*b*d];
const diff = ([a,b],[c,d])=>Number(a*d-b*c)/Number(b*d);
const number = ([a,b])=>Number(a)/Number(b);
const turn = ([x,y],[s,t],[u,v])=>(s-x)*(v-y)-(t-y)*(u-x);

// Integer coordinates and rational event ordering avoid slivers caused
// by nearly coincident diagonals. Only the reported measures use Number.
function cellsOf(points,triangles) {
  let scale = 1;
  while (!points.flat().every(v=>Number.isSafeInteger(v*scale))) {
    scale*=2;
    if (scale>2**40) throw Error('Unsupported coordinate precision');
  }
  const grid = points.map(p=>p.map(v=>BigInt(v*scale)));
  return sweepGrid(grid,triangles,scale);
}

// The caller supplies integer coordinates in units of 1/scale and new
// triangle records with zero masks. Bits refer only to this arrangement.
export function sweepGrid(grid,triangles,scale) {
  const cuts = grid.map(([x])=>fraction(x)), edges = new Map();
  for (const tri of triangles) {
    const vertices = tri.indices.map(i=>grid[i]);
    const area = turn(...vertices);
    tri.sign = area<0n?-1:area>0n?1:0;
    if (!tri.sign) continue;
    for (const [i,a] of tri.indices.entries()) {
      const b = tri.indices[(i+1)%3], key = [Math.min(a,b),Math.max(a,b)].join('/');
      let [x,y] = grid[a], [s,t] = grid[b];
      if (x===s) continue;
      if (x>s) [x,y,s,t]=[s,t,x,y];
      if (!edges.has(key)) edges.set(key,{x,s,dx:s-x,dy:t-y,c:y*s-t*x,uses:[]});
      edges.get(key).uses.push(tri);
    }
  }
  const lines = [...edges.values()];
  for (const [i,a] of lines.entries()) for (const b of lines.slice(i+1)) {
    const det = a.dy*b.dx-b.dy*a.dx;
    if (!det) continue;
    const cut = fraction(b.c*a.dx-a.c*b.dx,det);
    if ([a,b].every(e=>cut[0]>e.x*cut[1] && cut[0]<e.s*cut[1])) cuts.push(cut);
  }
  cuts.sort(cmp);
  const cells = [];
  for (let i=1;i<cuts.length;i++) {
    const l = cuts[i-1], r = cuts[i];
    if (!cmp(l,r)) continue;
    const x = mid(l,r);
    const events = lines.filter(e=>e.x*x[1]<x[0] && e.s*x[1]>x[0]).map(e=>({
      y:fraction(e.dy*x[0]+e.c*x[1],e.dx*x[1]),uses:e.uses,
    })).sort((a,b)=>cmp(a.y,b.y));
    const active = new Set();
    let bottom;
    for (const {y,uses} of events) {
      if (active.size && cmp(bottom,y)<0) {
        const bit = 1n<<BigInt(cells.length);
        for (const tri of active) tri.mask |= bit;
        // No crossing inside this slab, so midpoint integration is exact.
        cells.push({bit,area:diff(r,l)*diff(y,bottom)/(scale*scale),
          probe:[number(x)/scale,number(mid(bottom,y))/scale]});
      }
      for (const t of uses) if (!active.delete(t)) active.add(t);
      bottom = y;
    }
    if (active.size) throw Error('Unpaired sweep');
  }
  return cells;
}

// Pick a large interior cell that separates the most still-indistinguishable
// pairs. Ties use area. These are sample locations, not measured UE2 pixels.
function selectProbes(cells,masks) {
  let pairs = masks.flatMap((m,i)=>masks.slice(i+1).map(n=>m^n));
  const probes = [];
  while (pairs.length) {
    let best, score = 0;
    for (const c of cells) {
      const n = pairs.filter(d=>d&c.bit).length;
      if (n>score || (n && n===score && c.area>best.area)) {
        score = n;
        best = c;
      }
    }
    if (!best) throw Error('Indistinguishable classes');
    probes.push(best);
    pairs = pairs.filter(d=>!(d&best.bit));
  }
  return probes;
}

// Independent point-in-triangle check for the reported numeric probes.
// Mark boundary contacts as ambiguous instead of choosing a raster rule.
function validateProbes(points,probes,choices,variants,classes) {
  function test(p,i) {
    for (const {id,group} of variants) {
      let hit = false;
      for (const indices of choices[id]) {
        const tri = indices.map(j=>points[j]);
        if (!turn(...tri)) continue;
        const sides = tri.map((v,k)=>turn(v,tri[(k+1)%3],p));
        if (sides.some(x=>x>0) && sides.some(x=>x<0)) continue;
        if (sides.includes(0)) return false;
        hit = true;
      }
      if (String(Number(hit))!==classes.find(c=>c.id===group.both).hits[i]) return false;
    }
    return true;
  }
  if (!probes.every(test)) throw Error('Probe differs from exact cell');
  return probes.map((p,i)=>test(p.map(Math.fround),i));
}

export function footprint(points) {
  const choices = layouts(points.length);
  const triangles = new Map();
  for (const layout of choices) for (const indices of layout)
    triangles.set(indices.join(),{indices,mask:0n});
  const cells = cellsOf(points,[...triangles.values()]);
  const area = mask=>cells.reduce((s,c)=>mask&c.bit?s+c.area:s,0);
  const groups = {positive:new Map(),negative:new Map(),both:new Map()};
  let winding;
  const variants = choices.map((layout,id)=>{
    const tris = layout.map(t=>triangles.get(t.join()));
    const masks = {positive:0n,negative:0n};
    for (const t of tris) if (t.sign) masks[t.sign>0?'positive':'negative'] |= t.mask;
    masks.both = masks.positive | masks.negative;
    const signed = cells.map(c=>tris.reduce((n,t)=>t.mask&c.bit?n+t.sign:n,0));
    if (!winding) winding = signed;
    else if (winding.some((x,i)=>x!==signed[i])) throw Error('Winding changed');
    const group = {};
    for (const [name,map] of Object.entries(groups)) {
      if (!map.has(masks[name])) map.set(masks[name],id);
      group[name] = map.get(masks[name]);
    }
    return {id,group,zero:tris.filter(t=>!t.sign).length,reversed:tris.filter(t=>t.sign<0).length};
  });
  const fan = choices.findIndex(layout=>layout.every(t=>t.includes(0)));
  const coverage = {};
  for (const [name,map] of Object.entries(groups)) {
    const masks = [...map.keys()];
    const union = masks.reduce((a,b)=>a|b), common = masks.reduce((a,b)=>a&b);
    const different = union^common;
    const probes = selectProbes(cells,masks);
    const classes = [...map].map(([mask,id])=>({id,area:area(mask),
      hits:probes.map(c=>Number(!!(mask&c.bit))).join('')}));
    coverage[name] = {classes,common:area(common),variable:area(different),
      probes:probes.map(c=>c.probe),fan:variants[fan].group[name]};
  }
  const both = coverage.both;
  both.stableProbeF32 = validateProbes(points,both.probes,choices,variants,both.classes);
  const fill = cells.reduce((s,c,i)=>winding[i]?s|c.bit:s,0n);
  return {variants,fan,coverage,nonzero:area(fill),maxWinding:Math.max(0,...winding.map(Math.abs))};
}

// Check for a whole contiguous triangle list, ignoring triangle order and
// winding. A byte match alone cannot bind a draw call to this node.
const triple = ids=>ids.slice().sort((a,b)=>a-b).join('/');
const signature = tris=>tris.map(triple).sort().join('|');

export function searchLists(data,rows) {
  const starts = new Map(), hits = [];
  for (const {id,start,pointIds} of rows) {
    const choices = layouts(pointIds.length);
    const formats = {point:pointIds,section:pointIds.map((_,i)=>start+i),local:pointIds.map((_,i)=>i)};
    for (const [format,ids] of Object.entries(formats)) {
      const variants = new Map(choices.map((tris,i)=>[signature(tris.map(t=>t.map(j=>ids[j]))),i]));
      const entry = {id,format,variants,ids,count:ids.length-2};
      for (const first of ids) {
        if (!starts.has(first)) starts.set(first,new Map());
        const seconds = starts.get(first);
        for (const second of ids) if (second!==first) {
          if (!seconds.has(second)) seconds.set(second,[]);
          seconds.get(second).push(entry);
        }
      }
    }
  }
  for (const width of [2,4]) {
    const read = width===2?i=>data.readUInt16LE(i):i=>data.readUInt32LE(i);
    for (let at=0;at+3*width<=data.length;at++) {
      const options = starts.get(read(at))?.get(read(at+width));
      if (!options) continue;
      const third = read(at+2*width);
      if (third===read(at) || third===read(at+width)) continue;
      for (const {id,format,variants,ids,count} of options) {
        if (!ids.includes(third)) continue;
        if (at+3*width*count>data.length) continue;
        if (count>1 && (read(at+3*width)===read(at+4*width) || !ids.includes(read(at+3*width)))) continue;
        const tris = Array.from({length:count},(_,i)=>[0,1,2].map(j=>read(at+width*(3*i+j))));
        const variant = variants.get(signature(tris));
        if (variant!==undefined) hits.push({id,format,width,at,variant});
      }
    }
  }
  return hits;
}

export function checkExport(bytes) {
  const sha256 = createHash('sha256').update(bytes).digest('hex');
  if (sha256!=='fdb2714df220f10dab1f0814c74bbd7bdc5388a37016561cc05b4fa2f3733b72' ||
      bytes.toString('latin1').trim().split(/\s+/).join(' ')!==
      'Begin Brush Name=Model400 Begin PolyList End PolyList End Brush')
    throw Error('Unexpected Model400 export');
  return {sha256,polygons:0};
}

function analyze(tree,id) {
  const {p} = tree.nodes[id], pointIds = tree.polygons[id].ids;
  const axis = p.slice(0,3).findIndex(x=>Math.abs(x)===1);
  if (axis<0 || p.slice(0,3).some((v,i)=>i!==axis && v!==0)) throw Error('Expected axial plane');
  const points = pointIds.map(j=>tree.positions[j]);
  const depths = points.map(q=>q[axis]);
  const u = (axis+1)%3, v = (axis+2)%3;
  const project = loop=>loop.map(q=>[q[u],p[axis]*q[v]]);
  const source = footprint(project(points));
  // Keep UE axis labels. The Y/Z swap and index reversal cancel in the sign.
  const local = footprint(project(points.map(q=>q.map((x,i)=>Math.fround((x-origin[i])/100)))));
  const stable = JSON.stringify(source.variants)===JSON.stringify(local.variants);
  return {id,...tree.ranges[id],pointIds,axis,u,v,sign:p[axis],depthRangeUE:Math.max(...depths)-Math.min(...depths),
    choices:layouts(points.length),stable,source,local};
}

// The V198 owner can span several Model400 nodes. Compare only the chosen
// projection samples, without treating V198 as evidence of UE2 draw calls.
export function sampleOwner(triangles,{u,v,sign,axis,source}) {
  if (!triangles.length) throw Error('Missing V198 face');
  const world = triangles.map(t=>t.map(([x,y,z])=>[100*x-81920,100*z+147456,100*y]));
  const depth = world.flat().map(p=>p[axis]);
  const projected = world.map(t=>t.map(p=>[p[u],sign*p[v]])).filter(t=>turn(...t));
  const {probes,classes,fan} = source.coverage.both;
  const hits = probes.map(q=>{
    let boundary = false;
    for (const t of projected) {
      const sides = t.map((a,i)=>turn(a,t[(i+1)%3],q));
      if (sides.some(x=>x>0) && sides.some(x=>x<0)) continue;
      if (!sides.includes(0)) return '1';
      boundary = true;
    }
    return boundary?'?':'0';
  }).join('');
  const match = classes.find(c=>c.hits===hits)?.id??null;
  return {depth:[Math.min(...depth),Math.max(...depth)],hits,match,fanMatches:match===fan};
}

export function inspectCoverage(preview,modelExport) {
  const {report:editor} = checkedLevel();
  let tree, saved;
  const {report} = extract('17_22',undefined,(model,t)=>{
    saved = verifySections(model,t);
    tree = t;
  });
  const rows = report.rejected.map(({id,ref,face})=>({...analyze(tree,id),ref,face}));
  const hits = searchLists(tree.data,rows);
  const variable = rows.filter(r=>r.source.coverage.both.probes.length);
  const key = r=>r.ref+'/'+r.face;
  const mesh = replay(preview,variable.map(key));
  for (const row of variable) {
    const nodes = tree.polygons.filter(p=>key(p)===key(row)).length;
    row.v198 = {nodes,...sampleOwner(mesh.get(key(row)),row)};
  }
  return {level:editor.sha256,model:modelExport?checkExport(readFileSync(modelExport)):null,
    sections:saved.sections.length,corners:saved.corners,hits,rows};
}

if (process.argv[1] && import.meta.url===pathToFileURL(process.argv[1]).href) {
  const [file,preview,modelExport,...extra] = process.argv.slice(2);
  if (!file || !preview || extra.length) throw Error('Expected new JSON path, V198 preview and optional Model400 T3D');
  const r = inspectCoverage(preview,modelExport);
  writeFileSync(file,JSON.stringify(r,null,2),{flag:'wx'});
  console.log({nodes:r.rows.length,variants:r.rows.reduce((n,t)=>n+t.choices.length,0),
    variable:r.rows.filter(t=>t.source.coverage.both.variable>0).length,
    stable:r.rows.filter(t=>t.stable).length,hits:r.hits.length});
}
