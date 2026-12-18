// Private V214 diagnostic. Keep the 3D CSG history and the XY rounding
// experiment separate. Neither changes the geometry sent to the compiler.
import {writeFileSync} from 'node:fs';
import {join} from 'node:path';
import {pathToFileURL} from 'node:url';
import {extract} from './bsp-direct.mjs';
import {analyze,plan} from './bsp-history.mjs';
import {projectedLayers} from './bsp-v213.mjs';

const base = '369/4';
const peers = ['169/5','304/5','239/5','246/5'];
const pairs = peers.map(k=>[k,base]);
const fan = points=>points.slice(2).map((p,i)=>[points[0],points[i+1],p]);
const union = masks=>masks.reduce((a,b)=>a|b,0n);
const rounded = points=>points.map(p=>p.map(Math.fround));

function rectangle(points) {
  const [xs,ys] = [0,1].map(i=>[...new Set(points.map(p=>p[i]))].sort((a,b)=>a-b));
  if (points.length!==4 || xs.length!==2 || ys.length!==2 ||
      new Set(points.map(p=>p.slice(0,2).join())).size!==4 ||
      points.some(([x,y],i)=>x!==points[(i+1)%4][0] && y!==points[(i+1)%4][1]))
    throw Error('Expected ordered XY rectangle');
  return [xs[0],ys[0],xs[1],ys[1]];
}

// Disjoint positive-area pieces of A outside B. Coordinates are world UE.
export function strips([x,y,u,v],[a,b,c,d]) {
  const l = Math.max(x,a), r = Math.min(u,c), lo = Math.max(y,b), hi = Math.min(v,d);
  const ranges = l>=r || lo>=hi ? [[x,y,u,v]] :
    [[x,y,l,v],[r,y,u,v],[l,y,r,lo],[l,hi,r,v]];
  return ranges.filter(([x,y,u,v])=>x<u && y<v).map(([x,y,u,v])=>({
    bounds:[x,y,u,v],widthUE:u-x,heightUE:v-y,areaM2:(u-x)*(v-y)/10000,
  }));
}

function nativeSurface() {
  const draws = new Map(), mesh = [], ids = new Set(), disputed = [];
  const {report} = extract('17_22',(i,indices)=>draws.set(i,indices));
  const counts = Object.fromEntries([base,...peers].map(k=>[k,0]));
  for (const node of report.nodes) {
    const {ref,face} = report.surfaces[node.surface], key = ref+'/'+face;
    if (!(key in counts)) continue;
    counts[key]++;
    if (key!==base) continue;
    const points = node.ids.map(i=>report.positions[i]);
    for (const i of node.ids) ids.add(i);
    const draw = draws.get(node.id);
    if (!draw) {
      // V212/V213 found a single two-sided XY footprint for this node.
      if (node.id!==2151) throw Error('Unexpected rejected loop');
      disputed.push(node.id);
      mesh.push(...fan(points));
    } else {
      for (let i=0;i<draw.length;i+=3) mesh.push(draw.slice(i,i+3).map(j=>points[j]));
    }
  }
  const corners = [...ids].map(id=>({id,p:report.positions[id]}));
  return {counts,disputed,mesh,origin:report.origin,corners};
}

function height(points,axis) {
  const z = points[0]?.[axis];
  if (!Number.isFinite(z) || points.some(p=>p[axis]!==z)) throw Error('Non-horizontal stage');
  return z;
}

// Compare masks on one shared arrangement. In particular, equal area in
// two different places must not pass the symmetric difference checks.
export function compareMasks(area,model,primary,rows) {
  const only = primary.replay&~model;
  const actual = union(rows.map(r=>r.replay));
  const source = union(rows.map(r=>r.placed));
  const rounded = union(rows.map(r=>r.rounded));
  const remainder = only&~actual;
  const predicted = rounded&~source;
  const cutout = primary.rounded&~rounded;
  return {
    roundedCutoutExact:cutout===model,cutoutDifference:area(cutout^model),
    placedCutoutDifference:area((primary.placed&~source)^model),
    roundedOverlap:area(model&rounded),roundedOutsideBase:area(rounded&~primary.rounded),
    base:{placedVsPrepared:area(primary.placed^primary.prepared),
      preparedVsFinal:area(primary.prepared^primary.final),finalVsReplay:area(primary.final^primary.replay),
      roundedVsReplay:area(primary.rounded^primary.replay)},
    onlyModel:area(model&~primary.replay),onlyV198:area(only),
    opposed:area(only&actual),remainder:area(remainder),
    roundedDifference:area(only^rounded),predicted:area(predicted),
    residualDifference:area(remainder^predicted),
    owners:rows.map(r=>({
      key:r.key,placedVsPrepared:area(r.placed^r.prepared),preparedVsFinal:area(r.prepared^r.final),
      finalVsReplay:area(r.final^r.replay),overlap:area(only&r.replay),
      remainder:area(remainder&r.rounded),shiftedOutside:area(r.replay&~only),
    })),
  };
}

export function inspectTrace(dir) {
  let inputs;
  const history = analyze(dir,pairs,data=>{inputs=data;});
  const native = nativeSurface();
  const {placed,prepared,final,replay} = inputs;
  const {origin} = native;
  const layers = [];
  const register = (mesh,metres=false)=>{
    const xy = metres?([x,y,z])=>[x,z]:([x,y])=>[x-origin[0],y-origin[1]];
    return layers.push({metres,mesh:mesh.map(t=>t.map(xy))})-1;
  };
  const nativeIndex = register(native.mesh);
  const stages = [base,...peers].map(key=>{
    const points = placed.get(key), round = rounded(points);
    const heights = {placed:height(points,2),rounded:height(round,2)};
    const ids = {placed:register(fan(points)),rounded:register(fan(round))};
    for (const [name,data] of Object.entries({prepared,final,replay})) {
      const loops = data.get(key);
      heights[name] = height(loops.flat(),1)*100+origin[2];
      ids[name] = register(loops.flatMap(fan),true);
    }
    return {key,heights,ids};
  });
  const {masks,area} = projectedLayers(layers);
  const [primary,...others] = stages.map(({key,ids})=>({key,
    ...Object.fromEntries(Object.entries(ids).map(([name,i])=>[name,masks[i]])),
  }));
  const projection = compareMasks(area,masks[nativeIndex],primary,others);
  const faces = stages.map(({key,heights})=>{
    const points = placed.get(key), round = rounded(points);
    if (key===base) return {key,heights};
    const gapMM = Object.fromEntries(Object.entries(heights)
      .map(([stage,z])=>[stage,10*(z-stages[0].heights[stage])]));
    const corners = round.map(([x,y,z],i)=>({
      deltaXY:[x-points[i][0],y-points[i][1]],
      matches:native.corners.filter(c=>c.p[0]===x && c.p[1]===y)
        .map(c=>({id:c.id,deltaZ:c.p[2]-z})),
    }));
    const pieces = strips(rectangle(round),rectangle(points));
    return {key,heights,gapMM,corners,pieces};
  });
  return {history,model:{counts:native.counts,disputed:native.disputed},
    faces,projectionM2:projection};
}

if (process.argv[1] && import.meta.url===pathToFileURL(process.argv[1]).href) {
  const [mode,dir,file,...extra] = process.argv.slice(2);
  if (!file || extra.length || !['plan','report'].includes(mode))
    throw Error('Expected plan|report directory new-file');
  if (mode==='plan') writeFileSync(file,plan(join(dir,'visual-preview'),pairs).request,{flag:'wx'});
  else {
    const r = inspectTrace(dir);
    writeFileSync(file,JSON.stringify(r,null,2),{flag:'wx'});
    console.log(r.projectionM2);
  }
}
