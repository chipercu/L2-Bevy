// V221. Compare finite probes in the V198 operand history and Model400.
// The V220 limits only choose the stations. Re-evaluate both sides at
// the actual finite positions before comparing them.
import {writeFileSync} from 'node:fs';
import {join} from 'node:path';
import {pathToFileURL} from 'node:url';
import {compareContacts} from './bsp-v220.mjs';
import {readHistory,replayAll,crossing} from './bsp-history.mjs';
import {checkedLevel} from './bsp-v209.mjs';
import {locate} from './bsp-zone-audit.mjs';

const keys = ['299/0','299/3','151/3','151/4','299/4','281/0','281/2','165/4',
  '338/1','309/1','272/0','272/4','309/2','309/5','237/0'];
const local = ([x,y,z])=>[(x+81920)/100,z/100,(y-147456)/100];
const world = ([x,y,z])=>[x*100-81920,z*100+147456,y*100];

export function stations({left,right,sectors,section}) {
  const cuts = new Set(section.rows.flatMap(r=>r.changes.map(c=>c.xUE)));
  const xs = [...cuts,right[0]].sort((a,b)=>a-b);
  if (xs[0]!==left[0] || xs.at(-1)!==right[0]) throw Error('Station range mismatch');
  const short = sectors.some(r=>r.owners.includes('272/4'));
  // For 237/0 take two samples on either side of the observed crossing.
  // Distances are in UE, before division by 100.
  const radii = short?[0.00001,0.00002,0.0001,0.0005]:[0.05,0.5];
  return xs.slice(1).flatMap((end,i)=>{
    const start = xs[i], x = (start+end)/2;
    if (!(start<x && x<end)) throw Error('No interior station');
    return sectors.flatMap(({owners,paired,direction:[dy,dz]})=>radii.map(radius=>{
      const point = local([x,left[1]+dy*radius,left[2]+dz*radius]);
      return {start,end,owners,paired,radius,point,direction:[dy,dz],axis:[x,left[1],left[2]]};
    }));
  });
}

export function plan(preview) {
  const {segments} = compareContacts(preview);
  const probes = segments.flatMap(stations);
  if (probes.length!==56 || new Set(probes.map(r=>r.point.join())).size!==56)
    throw Error('Expected 56 distinct probes');
  const request = [...keys.map(k=>'face '+k.replace('/',' ')),
    ...probes.map(r=>'point '+r.point.join(' '))].join('\n')+'\n';
  return {probes,request,keys};
}

const dot = (p,n)=>p.reduce((s,v,k)=>s+v*n[k],0);
const keyOf = ({ref,face})=>ref+'/'+face;
const fan = loops=>loops.flatMap(q=>q.slice(2).map((c,i)=>[q[0],q[i+1],c]));

function source(h,brushes,key) {
  const [ref,face] = key.split('/').map(Number);
  const b = brushes.find(b=>b.ref===ref), op = h.candidate.brushes[b.orderIndex];
  const p = b.polygons[face], {location,prePivot} = b.sourceProperties;
  if (op.ref!==ref || op.affine.slice(0,9).join()!=='1,0,0,0,1,0,0,0,1' ||
      op.affine.slice(9).some((v,k)=>v!==location[k]-prePivot[k]) ||
      JSON.stringify(h.editable.brushes[b.orderIndex].polygons[face].vertices)!==JSON.stringify(p.vertices))
    throw Error('Unexpected input transform '+key);
  return {key,order:b.orderIndex,operation:op.operation,normal:p.normal,
    corners:p.vertices.map(v=>v.map((x,k)=>x+op.affine[9+k]))};
}

// Keep the signed constant of the node separate from that of the surface.
// A match after rounding does not establish the arithmetic used by UE2.
export function constants(corners,plane) {
  const ds = corners.map(v=>dot(v,plane));
  if (ds.length!==4 || !ds.every(Number.isFinite) || !Number.isFinite(plane[3]))
    throw Error('Expected four finite plane samples');
  return {ds,rounded:ds.map(Math.fround),matches:ds.every(d=>Math.fround(d)===plane[3])};
}

function faceReport(src,h,tree,replay) {
  const {key,corners} = src;
  const ids = tree.polygons.flatMap((p,i)=>keyOf(p)===key?[i]:[]);
  if (!ids.length) throw Error('Missing original face '+key);
  const plane = tree.nodes[ids[0]].p;
  const {ds,rounded,matches} = constants(corners,plane);
  const nodes = ids.map(id=>{
    const {p,surface} = tree.nodes[id];
    const points = tree.polygons[id].ids.map(index=>{
      const xyz = tree.positions[index];
      return {index,xyz,onPlane:dot(xyz,p)===p[3],roundedMatch:Math.fround(dot(xyz,p))===p[3]};
    });
    return {id,p,surfacePlane:tree.surfaces[surface].p,points};
  });
  function stage(loops) {
    if (!loops?.length) throw Error('Missing stage '+key);
    const values = loops.flat().map(p=>dot(world(p),plane));
    if (!values.length || !values.every(Number.isFinite)) throw Error('Invalid contour');
    return {pieces:loops.length,min:Math.min(...values),max:Math.max(...values)};
  }
  const changes = h.history.flatMap(row=>row.changed.filter(([r,f])=>r+'/'+f===key)
    .map(([,,loops])=>({ref:row.ref,order:row.order,...stage(loops)})));
  return {...src,ds,rounded,matches,nodes,prepared:stage(h.prepared.get(key)),changes,
    final:stage(h.final.get(key)),mesh:stage(replay.get(key))};
}

// Search the full set of placed corners, not just the owner of the
// splitting plane. Keep exact equality distinct from rounded equality.
function cornerSources(tree,brushes,h,indices) {
  const rows = indices.map(index=>({index,xyz:tree.positions[index],exact:[],rounded:[],
    incident:tree.polygons.filter(p=>p.ids.includes(index)).map(keyOf)}));
  for (const b of brushes) {
    const op = h.candidate.brushes[b.orderIndex];
    if (op.ref!==b.ref || op.affine.slice(0,9).join()!=='1,0,0,0,1,0,0,0,1')
      throw Error('Expected translations only');
    for (const [face,poly] of b.polygons.entries()) for (const [corner,v] of poly.vertices.entries()) {
      const placed = v.map((x,k)=>x+op.affine[k+9]);
      for (const row of rows) {
        const match = {ref:b.ref,face,corner};
        if (placed.every((x,k)=>x===row.xyz[k])) row.exact.push(match);
        if (placed.every((x,k)=>Math.fround(x)===row.xyz[k])) row.rounded.push(match);
      }
    }
  }
  return rows;
}

function volume(nodes,p) {
  const a = locate(nodes,p,true), b = locate(nodes,p,false);
  if ((a.leaf===-1)!==(b.leaf===-1) || a.zone!==b.zone ||
      !(a.leaf===-1 && a.zone===0 || a.leaf>=0 && a.zone>0)) throw Error('Ambiguous probe');
  return {...a,backOnZeroLeaf:b.leaf};
}

// Intersect the horizontal source edge with the line of the short
// contact. This test uses neither a model normal nor a plane constant.
export function sourceCut(corners,[,y,z]) {
  const edge = corners.filter(p=>p[2]===z);
  if (edge.length!==2) throw Error('Expected one horizontal edge');
  const [[a,b],[c,d]] = edge;
  if (d===b || y<Math.min(b,d) || y>Math.max(b,d)) throw Error('No unique source cut');
  return a+(c-a)*((y-b)/(d-b));
}

function shortCut(face,rows) {
  const [a,b,c,w] = face.nodes[0].p, axis = rows[0].axis;
  const x = sourceCut(face.corners,axis);
  const native = (w-b*axis[1]-c*axis[2])/a;
  const end = Math.max(...rows.filter(r=>r.owners.includes('272/4')).map(r=>r.end));
  return {source:x,native,end,sourceToEndMM:(end-x)*10,nativeToEndMM:(end-native)*10};
}

function wedge(rows,h,replay) {
  return rows.filter(r=>r.owners.join()==='151/3,299/3').map(({point,radius,owners})=>{
    const section = map=>{
      const [lo,hi] = owners.map(key=>crossing(fan(map.get(key)),point,[0,0,1]));
      if (!(lo<0 && hi>0)) throw Error('Probe outside V198 wedge');
      return {lo,hi,widthMM:hi-lo};
    };
    return {point,radius,prepared:section(h.prepared),final:section(h.final),mesh:section(replay)};
  });
}

// Sensitivity experiment. Only change one node constant in a private
// point-query copy. Never use it with the unmodified saved plane lists.
export function trial(nodes,id,ds,rows) {
  const changed = nodes.slice(), node = nodes[id];
  const variants = [...new Set(ds)].map(w=>{
    changed[id] = {...node,p:[...node.p.slice(0,3),w]};
    const flips = [];
    for (const [i,r] of rows.entries()) {
      const next = volume(changed,world(r.point));
      if ((next.leaf===-1)!==(r.model.leaf===-1))
        flips.push({i,leaf:next.leaf,agrees:(next.leaf===-1)===Boolean(r.state)});
    }
    return {w,flips};
  });
  return {id,variants};
}

function transverse(rows,h,replay) {
  const byX = new Map();
  for (const row of rows) if (row.owners.join() === '272/4,309/2') {
    const x = row.axis[0];
    if (!byX.has(x)) byX.set(x,[]);
    byX.get(x).push(row);
  }
  return [...byX.values()].map(group=>{
    const {axis,direction:[dy,dz]} = group[0], anchor = local(axis), ray = [0,dz,dy];
    const depth = loops=>crossing(fan(loops),anchor,ray);
    const prepared = depth(h.prepared.get('237/0')), final = depth(h.final.get('237/0'));
    // Search the complete mesh in the interval between finite probes.
    // Zero-distance triangles of the contact itself lie outside this range.
    const mm = group.map(r=>10*r.radius), hits = [];
    for (const [key,tris] of replay) for (const tri of tris) {
      const d = crossing([tri],anchor,ray);
      if (d!==null && d>Math.min(...mm) && d<Math.max(...mm)) hits.push({key,d});
    }
    return {axis,mm,states:group.map(r=>r.state),prepared,final,hits};
  });
}

export function inspect(dir) {
  const preview = join(dir,'visual-preview'), {probes,request} = plan(preview);
  const h = readHistory(dir,keys,request,probes.length);
  const {tree,brushes} = checkedLevel(), replay = replayAll(preview);
  const rows = probes.map((probe,i)=>{
    const state = h.state[i], model = volume(tree.nodes,world(probe.point));
    if (state===-1) throw Error('Unresolved CSG probe '+i);
    const steps = h.events.filter(e=>e.hits[i]!==0).map(e=>({
      ref:e.ref,order:e.order,op:e.op,hit:e.hits[i],state:e.state[i],
    }));
    return {...probe,state,model,steps};
  });
  const faces = ['299/0','338/1','309/1','237/0'].map(key=>
    faceReport(source(h,brushes,key),h,tree,replay));
  const corners = cornerSources(tree,brushes,h,[1143,1147,4276,4277,4295,4300]);
  const trials = faces.slice(0,2).map(f=>trial(tree.nodes,f.nodes[0].id,f.ds,rows));
  return {steps:h.history.length,rows,faces,corners,trials,transverse:transverse(rows,h,replay),
    shortCut:shortCut(faces.find(f=>f.key==='338/1'),rows),wedge:wedge(rows,h,replay),
    modelDifferences:rows.filter(r=>Boolean(r.state)!==(r.model.leaf===-1)).length,
    pairDifferences:rows.filter(r=>Boolean(r.state)!==r.paired).length};
}

if (process.argv[1] && import.meta.url===pathToFileURL(process.argv[1]).href) {
  const [mode,dir,out,...extra] = process.argv.slice(2);
  if (!out || extra.length || !['plan','report'].includes(mode))
    throw Error('Expected plan|report, input directory and new output path');
  const text = mode==='plan'?plan(dir).request:JSON.stringify(inspect(dir),null,2)+'\n';
  writeFileSync(out,text,{flag:'wx'});
}
