// Local audit of the strip on 272/0 and the six regressions in V222.
import {writeFileSync} from 'node:fs';
import {join} from 'node:path';
import {pathToFileURL} from 'node:url';
import {directFaces} from './bsp-direct-compare.mjs';
import {layerAreas} from './bsp-coverage.mjs';
import {crossing,intervals,readHistory,replayAll} from './bsp-history.mjs';
import {plan} from './bsp-v221.mjs';
import {inspect} from './bsp-v222.mjs';

const key = '272/0';
const fan = loops=>loops.flatMap(p=>p.slice(2).map((q,i)=>[p[0],p[i+1],q]));
const project = tris=>tris.map(t=>t.map(([x,z])=>[x,z]));

// Regional coordinates in metres, depth along UE Y.
export function strip(corners,cutters) {
  const depth = corners[0][2];
  const [lo,hi] = [...new Set(corners.map(p=>p[1]))].sort((a,b)=>a-b);
  const end = Math.max(...corners.map(p=>p[0]));
  const edges = cutters.map(([x,z,y])=>[x,z,y-depth]);
  const xs = [lo,hi].map(z=>{
    const pair = edges.filter(p=>p[1]===z).sort((a,b)=>a[0]-b[0]);
    const [a,b] = pair;
    if (pair.length!==2 || !(a[2]>0 && b[2]<0 && a[0]<end && end<=b[0]))
      throw Error('Expected a crossing on each edge');
    return a[0]+(b[0]-a[0])*a[2]/(a[2]-b[2]);
  });
  if (corners.length!==4 || cutters.length!==4 || xs[0]!==xs[1] || !(xs[0]<end) ||
      corners.some(p=>p[2]!==depth || ![lo,hi].includes(p[1])))
    throw Error('Unexpected strip geometry');
  const start = xs[0];
  return {start,end,lo,hi,depth,offsetsMM:edges.map(p=>p[2]*1000),
    area:(end-start)*(hi-lo)};
}

function measure(h,preview) {
  const {report,byKey} = directFaces();
  const corners = (ref,face)=>{
    const b = h.editable.brushes.find(b=>b.ref===ref);
    const op = h.candidate.brushes[b.orderIndex];
    if (op.ref!==ref || op.operation!=='subtract' || op.affine.slice(0,9).join()!=='1,0,0,0,1,0,0,0,1')
      throw Error('Unexpected operand');
    return b.polygons[face].vertices.map(v=>{
      const [x,y,z] = v.map((a,i)=>a+op.affine[9+i]-report.origin[i]);
      return [x/100,z/100,y/100];
    });
  };
  const box = strip(corners(272,0),corners(375,2));
  const {start,end,lo,hi,depth,area} = box;
  const rect = fan([[[start,lo],[end,lo],[end,hi],[start,hi]]]);
  const mesh = replayAll(preview);
  const overlap = tris=>layerAreas([rect,project(tris)])[3];
  const stages = h.history.flatMap(row=>row.changed.filter(([r,f])=>r+'/'+f===key)
    .map(([,,loops])=>({ref:row.ref,area:overlap(fan(loops)),
      boundary:Math.min(...loops.flat().map(p=>Math.abs(p[0]-start)))})));
  const layers = layerAreas([rect,project(mesh.get(key)),project(byKey.get(key))]);
  if (Math.abs(layers[3]-area)>1e-9 || layers[2]>1e-9)
    throw Error('Strip does not account for the mesh difference');

  // Conservative depth bounds from all original loops, even rejected ones.
  const nearby = [];
  for (const n of report.nodes) {
    const points = n.ids.map(i=>report.positions[i].map((v,k)=>(v-report.origin[k])/100));
    if (!points.some(p=>p[0]>start) || !points.some(p=>p[0]<end) ||
        !points.some(p=>p[2]>lo) || !points.some(p=>p[2]<hi)) continue;
    const ys = points.map(p=>p[1]-depth);
    const {ref,face} = report.surfaces[n.surface];
    nearby.push({id:n.id,key:ref+'/'+face,min:Math.min(...ys),max:Math.max(...ys)});
  }
  if (nearby.some(v=>v.min<=0 && v.max>=0)) throw Error('Possible same-depth coverage');
  const lower = nearby.filter(v=>v.max<0).sort((a,b)=>b.max-a.max)[0];
  const upper = nearby.filter(v=>v.min>0).sort((a,b)=>a.min-b.min)[0];
  const bounds = [lower,upper].map(v=>({...v,area:overlap(byKey.get(v.key))}));
  const sections = [0.25,0.5,0.75,0.99].map(t=>{
    const point = [start+(end-start)*t,(lo+hi)/2,depth];
    const normal = [0,0,1];
    const hitsMM = [key,'375/2'].map(k=>crossing(mesh.get(k),point,normal));
    return {point,hitsMM,path:intervals(report,point,normal,-2200,3800)};
  });
  return {box,stages,bounds,sections,oppositeArea:overlap(mesh.get('375/2'))};
}

export function audit(root) {
  const {runs} = inspect(root);
  const preview = join(root,'original','preview');
  const {keys,request,probes} = plan(preview);
  const histories = Object.fromEntries(Object.keys(runs).map(name=>[name,
    readHistory(join(root,name),keys,request,probes.length,join(root,'original-roles.json'))]));
  const regressions = runs.corner.differences.filter(i=>!runs.original.differences.includes(i))
    .map(i=>{
      const trace = Object.entries(histories).map(([name,h])=>{
        const hits = h.events.filter(e=>e.hits[i]!==0).map(e=>[e.ref,e.op,e.hits[i]]);
        return {name,hits,state:h.state[i],differs:runs[name].differences.includes(i)};
      });
      return {i,probe:probes[i],trace};
    });
  return {...measure(histories.original,preview),regressions};
}

if (process.argv[1] && import.meta.url===pathToFileURL(process.argv[1]).href) {
  const [root,out,...more] = process.argv.slice(2);
  if (!out || more.length) throw Error('Expected trial root and new report path');
  writeFileSync(out,JSON.stringify(audit(root),null,2)+'\n',{flag:'wx'});
}
