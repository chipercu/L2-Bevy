// Private V198 replay. Choose probes before compiling, then verify the completed trace.
import {createHash} from 'node:crypto';
import {readFileSync,writeFileSync} from 'node:fs';
import {join} from 'node:path';
import {pathToFileURL} from 'node:url';
import {decodeMesh} from '../../bsp-webgpu-precision.mjs';
import {extract} from './bsp-direct.mjs';
import {faceFrame,layerAreas} from './bsp-coverage.mjs';
import {locate} from './bsp-zone-audit.mjs';

const defaultPairs = [['169/5','369/4'],['208/1','272/3'],['132/3','249/3'],['132/3','317/1']];
const keys = [...new Set(defaultPairs.flat())];
const sub = (a,b)=>a.map((x,i)=>x-b[i]);
const dot = (a,b)=>a.reduce((s,x,i)=>s+x*b[i],0);
const move = (p,n,t)=>p.map((x,i)=>x+n[i]*t);
const fan = loops=>loops.flatMap(ps=>ps.slice(2).map((q,i)=>[ps[0],ps[i+1],q]));
const local = ([x,y,z])=>[(x+81920)/100,z/100,(y-147456)/100];
const world = ([x,y,z])=>[x*100-81920,z*100+147456,y*100];

function pinned(file,hash) {
  const bytes = readFileSync(file);
  if (createHash('sha256').update(bytes).digest('hex')!==hash) throw Error('Unexpected '+file);
  return bytes;
}

export function replay(dir,selected=keys) {
  const all = replayAll(dir);
  return new Map(selected.map(k=>[k,all.get(k)??[]]));
}

export function readReplayMesh(dir) {
  const b = pinned(join(dir,'diagnostic-collision.bci1'),
    'e7f414dd4b6c5294fe3d2e0a9b83f8e6f2cb6c86430f634fa581447d2e05861c');
  const rows = pinned(join(dir,'solid-owners.csv'),
    'f5c15fdb6d3e46c1474631babbf43ec72f25813f0b308e54fb551b40c04dc07f')
    .toString().trim().split(/\r?\n/).slice(1);
  const {positions,indices} = decodeMesh(Uint8Array.from(b).buffer);
  if (rows.length*3!==indices.length) throw Error('Triangle count mismatch');
  const owners = rows.map((row,i)=>{
    const [id,ref,face] = row.split(',').map(Number);
    if (id!==i) throw Error('Triangle order mismatch');
    return ref+'/'+face;
  });
  return {positions,indices,owners};
}

export function replayAll(dir) {
  const {positions,indices,owners} = readReplayMesh(dir);
  const v = new Map();
  for (const [i,key] of owners.entries()) {
    if (!v.has(key)) v.set(key,[]);
    v.get(key).push([0,1,2].map(j=>{
      const k = 3*indices[3*i+j];
      return Array.from(positions.slice(k,k+3));
    }));
  }
  return v;
}

const project = ({origin,axis,second},tri)=>tri.map(p=>{
  const d = sub(p,origin);
  return [dot(d,axis),dot(d,second)];
});

// The two sides need not be parallel. Intersect their actual triangles at one
// common projection coordinate outside the primary source key's coverage.
export function sample(a,b,native) {
  const frame = faceFrame([],a), {origin,axis,second,normal} = frame;
  const tris = new Map();
  const layers = [native,a,b].map(group=>group.map(t=>{
    const uv = project(frame,t);
    tris.set(uv,t);
    return uv;
  }));
  let best;
  const areas = layerAreas(layers,(mask,size,x,y,active)=>{
    if (mask!==6 || size<=(best?.size??0) || active[1].size!==1 || active[2].size!==1) return;
    best = {size,x,y,first:tris.get([...active[1]][0]),second:tris.get([...active[2]][0])};
  });
  if (!best) throw Error('No unique overlapping sample');
  const p = move(move(origin,axis,best.x),second,best.y);
  const depth = (tri,sign)=>{
    const n = faceFrame([],[tri]).normal;
    if (sign*dot(n,normal)<0.99) throw Error('Unexpected orientation');
    return dot(n,sub(tri[0],p))/dot(n,normal);
  };
  const left = depth(best.first,1), right = depth(best.second,-1);
  const points = [Math.min(left,right)-0.005,(left+right)/2,Math.max(left,right)+0.005]
    .map(d=>move(p,normal,d));
  return {normal,points,overlap:areas[6],signedMM:(right-left)*1000};
}

// Split the complete probe segment by reachable Model400 planes. The third
// link is not a branch of the V204 point query. Report open intervals only.
export function intervals(report,p,n,lo,hi,frontOnZero=true) {
  const result = [];
  const direction = [n[0],n[2],n[1]].map(x=>x/10); // UE per mm
  const anchor = world(p);
  function visit(id,l,h,enteredAt) {
    const node = report.nodes[id], plane = node.p.slice(0,3);
    const distance = dot(plane,anchor)-node.p[3], speed = dot(plane,direction);
    const cut = speed ? -distance/speed : NaN;
    function branch(side,a,b,entry=enteredAt) {
      const next = node.links[side];
      if (next!==-1) visit(next,a,b,entry);
      else {
        const zone = node.pair[side], leaf = node.leaves[side];
        const hit = locate(report.nodes,world(move(p,n,(a+b)/2000)),frontOnZero);
        if (hit.zone!==zone || hit.leaf!==leaf) throw Error('Inconsistent interval midpoint');
        result.push({lo:a,hi:b,id,entry,zone,leaf});
      }
    }
    if (l<cut && cut<h) {
      branch(Number(speed<0),l,cut);
      const {ref,face} = report.surfaces[node.surface];
      branch(Number(speed>0),cut,h,{id,key:ref+'/'+face});
    } else {
      const d = distance+speed*((l+h)/2);
      branch(Number(frontOnZero?d>=0:d>0),l,h);
    }
  }
  visit(0,lo,hi,null);
  return result;
}

export function plan(preview,pairs=defaultPairs) {
  const keys = [...new Set(pairs.flat())];
  const v = replay(preview,keys), native = new Map(keys.map(k=>[k,[]])), draws = new Map();
  const {report} = extract('17_22',(id,indices)=>draws.set(id,indices));
  const triangles = node=>{
    const points = node.ids.map(id=>local(report.positions[id]));
    const indices = draws.get(node.id), tris = [];
    for (let i=0;i<indices.length;i+=3) tris.push(indices.slice(i,i+3).map(j=>points[j]));
    return tris;
  };
  for (const node of report.nodes) {
    const {ref,face} = report.surfaces[node.surface];
    const dest = native.get(ref+'/'+face);
    if (!dest) continue;
    if (!node.draw) {
      if (ref!==369 || face!==4) throw Error('Incomplete primary surface');
      continue;
    }
    dest.push(...triangles(node));
  }
  const samples = pairs.map(([a,b])=>{
    const s = sample(v.get(a),v.get(b),native.get(a));
    const nativeHits = s.points.map(p=>locate(report.nodes,world(p),true));
    const stable = s.points.every((p,i)=>{
      const {zone,leaf} = locate(report.nodes,world(p),false);
      return zone===nativeHits[i].zone && leaf===nativeHits[i].leaf;
    });
    const radius = Math.abs(s.signedMM)/2+5;
    const trace = tie=>intervals(report,s.points[1],s.normal,-radius,radius,tie);
    const segments = trace(true);
    if (JSON.stringify(segments)!==JSON.stringify(trace(false))) throw Error('Ambiguous native segment');
    for (const {entry} of segments) {
      if (!entry) continue;
      const node = report.nodes[entry.id];
      if (!node.draw) throw Error('Unverified splitting polygon');
      entry.polygonMM = crossing(triangles(node),s.points[1],s.normal);
    }
    // The plane of a split extends beyond the finite polygon stored at the node.
    const finite = [], unresolved = [];
    const ends = [s.points[0],s.points[2]];
    for (const node of report.nodes) {
      const vs = node.ids.map(id=>local(report.positions[id]));
      if ([0,1,2].some(k=>Math.max(...vs.map(p=>p[k]))<Math.min(...ends.map(p=>p[k])) ||
          Math.min(...vs.map(p=>p[k]))>Math.max(...ends.map(p=>p[k])))) continue;
      if (!node.draw) {
        unresolved.push(node.id);
        continue;
      }
      const mm = crossing(triangles(node),s.points[1],s.normal);
      if (mm===null || Math.abs(mm)>radius) continue;
      const {ref,face} = report.surfaces[node.surface];
      finite.push({id:node.id,key:ref+'/'+face,mm});
    }
    return {a,b,...s,nativeHits,stable,segments,finite,unresolved};
  });
  const request = keys.map(k=>'face '+k.replace('/',' ')).concat(
    samples.flatMap(s=>s.points.map(p=>'point '+p.join(' ')))).join('\n')+'\n';
  return {v,samples,request};
}

// Intersect a line through the probe with all fragments of a single face.
// A shared diagonal can yield the same depth twice. Refuse distinct depths.
export function crossing(tris,p,n) {
  const depths = [];
  const cross = ([x,y,z],[u,v,w])=>[y*w-z*v,z*u-x*w,x*v-y*u];
  for (const [a,b,c] of tris) {
    const u = sub(b,a), w = sub(c,a), q = sub(p,a), h = cross(n,w);
    const det = dot(u,h);
    if (!det) continue;
    const i = dot(q,h)/det, j = dot(n,cross(q,u))/det;
    if (Math.min(i,j,1-i-j)<-1e-10) continue;
    const d = dot(w,cross(q,u))/det;
    if (!Number.isFinite(d)) throw Error('Nonfinite intersection');
    depths.push(d);
  }
  if (!depths.length) return null;
  if (Math.max(...depths)-Math.min(...depths)>1e-9) throw Error('Multiple depths');
  return depths[0]*1000;
}

export function update(state,op,hit) {
  if (!['union','subtract'].includes(op) || ![-1,0,1].includes(hit)) throw Error('Invalid history');
  const decisive = op==='union'?1:0;
  if (hit===1 || state===decisive) return decisive;
  return hit===0?state:-1;
}

// Shared validation for both the V208 triples and V221 transverse probes.
export function readHistory(dir,keys,request,count,roleFile=join(dir,'roles.candidate.json')) {
  const read = file=>readFileSync(join(dir,file));
  if (read('history.txt').toString()!==request) throw Error('Wrong probes');
  const bytes = read('compile.log');
  const log = bytes.toString(bytes[0]===255?'utf16le':'utf8').replace(/^\uFEFF/,'');
  if (!log.trimEnd().endsWith('Error: "contact collision precision loss"')) throw Error('Unexpected gate');
  const candidate = JSON.parse(pinned('bsp-v188-test2.bundle/candidate.json',
    'b080f753939ac4ff034796f88c066b88cb2989e664cfdd4ab790df65ee367b65'));
  const editable = JSON.parse(pinned('bsp-v188-test2.bundle/editable.json',
    '3b04d1873c8965da6632e8dc5908af131001ca167fda02cecef608ff6d65fa0b'));
  const roles = JSON.parse(pinned(roleFile,
    '0b6757c4082974879f821b0e802ead0b688f983540bbf676c6c542fe72c92ee8')).brushes;
  const history = read('history.jsonl').toString().trim().split(/\r?\n/).map(line=>JSON.parse(line));
  const steps = [...log.matchAll(/^CSG brush (\d+) order (\d+) (\w+): .*local polygons (\d+) -> (\d+)\r?$/gm)];
  const order = roles.flatMap((r,i)=>r.role==='solid'?[i]:[]);
  if (history.length!==240 || history.length!==steps.length || order.length!==history.length)
    throw Error('Incomplete history');
  const prepared = new Map(), final = new Map(), events = [];
  let state = Array(count).fill(0);
  const summarize = rows=>rows.map(([r,f,loops])=>[r+'/'+f,loops.length]);
  for (const [i,row] of history.entries()) {
    const {ref,hits,changed} = row, index = order[i], op = candidate.brushes[index];
    const [,id,pos,name,before,after] = steps[i];
    if (ref!==op.ref || ref!==roles[index].ref || index!==row.order || ref!==+id ||
        index!==+pos || op.operation!==name.toLowerCase() || hits.length!==state.length)
      throw Error('Step mismatch '+i);
    for (const [r,f,loops] of row.prepared) {
      const k = r+'/'+f;
      if (r!==ref || !keys.includes(k) || prepared.has(k)) throw Error('Unexpected input '+k);
      prepared.set(k,loops);
    }
    for (const [r,f,loops] of changed) {
      const k = r+'/'+f;
      if (!prepared.has(k)) throw Error('Change before input '+k);
      final.set(k,loops);
    }
    state = state.map((s,k)=>update(s,op.operation,hits[k]));
    if (hits.some(x=>x!==0) || changed.length || row.prepared.length)
      events.push({ref,order:index,op:op.operation,local:[+before,+after],hits,state,
        prepared:summarize(row.prepared),changed:summarize(changed)});
  }

  return {log,candidate,editable,prepared,final,events,history,state};
}

export function analyze(dir,pairs=defaultPairs,onFaces) {
  const keys = [...new Set(pairs.flat())];
  const {v,samples,request} = plan(join(dir,'visual-preview'),pairs);
  const {log,candidate,editable,prepared,final,events,history,state} =
    readHistory(dir,keys,request,samples.length*3);
  const raw = new Map(), rounded = new Map(), faces = [], placed = new Map();
  for (const k of keys) {
    const [ref,face] = k.split('/').map(Number);
    const b = editable.brushes.find(b=>b.ref===ref), op = candidate.brushes[b.orderIndex];
    if (op.ref!==ref || op.affine.slice(0,9).join()!=='1,0,0,0,1,0,0,0,1') throw Error('Expected translation');
    const points = b.polygons[face].vertices.map(p=>p.map((x,i)=>x+op.affine[i+9]));
    if (points.length!==4 || !prepared.has(k) || !final.has(k)) throw Error('Missing target '+k);
    placed.set(k,points);
    raw.set(k,[points.map(local)]);
    rounded.set(k,[points.map(p=>local(p.map(Math.fround)))]);
    const method = new RegExp('^brush '+ref+': (\\w+)','m').exec(log)?.[1];
    if (!method) throw Error('Missing preparation method');
    faces.push({key:k,method,input:prepared.get(k).length,afterCSG:final.get(k).length,
      triangles:v.get(k).length});
  }
  for (const [i,s] of samples.entries()) {
    const distance = (data,toTriangles=fan)=>{
      const offsets = [s.a,s.b].map(k=>crossing(toTriangles(data.get(k)),s.points[1],s.normal));
      if (offsets.includes(null)) throw Error('Missing intersection '+s.a+' '+s.b);
      return {offsets,signedMM:offsets[1]-offsets[0]};
    };
    s.distance = {placed:distance(raw),prepared:distance(prepared),afterCSG:distance(final),
      replay:distance(v,t=>t),roundedUE:distance(rounded)};
    s.changes = history.flatMap(row=>row.changed.flatMap(([ref,face,loops])=>{
      const key = ref+'/'+face;
      if (key!==s.a && key!==s.b) return [];
      return [{order:row.order,ref:row.ref,key,fragments:loops.length,
        offsetMM:crossing(fan(loops),s.points[1],s.normal)}];
    }));
    s.state = state.slice(i*3,i*3+3);
    s.steps = events.filter(e=>e.hits.slice(i*3,i*3+3).some(x=>x!==0))
      .map(e=>({ref:e.ref,order:e.order,op:e.op,hits:e.hits.slice(i*3,i*3+3),state:e.state.slice(i*3,i*3+3)}));
  }
  onFaces?.({placed,prepared,final,replay:v});
  return {steps:history.length,events,faces,samples};
}

if (process.argv[1] && import.meta.url===pathToFileURL(process.argv[1]).href) {
  const [mode,dir,out,...extra] = process.argv.slice(2);
  if (!out || extra.length || !['plan','report'].includes(mode)) throw Error('Expected plan|report directory new-file');
  if (mode==='plan') writeFileSync(out,plan(dir).request,{flag:'wx'});
  else writeFileSync(out,JSON.stringify(analyze(dir),null,2),{flag:'wx'});
}
