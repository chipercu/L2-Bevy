// V222. Measure the rejected trials. Keep the pinned V198 reference independent.
import {createHash} from 'node:crypto';
import {existsSync,readFileSync,writeFileSync} from 'node:fs';
import {join} from 'node:path';
import {pathToFileURL} from 'node:url';
import {decodeMesh} from '../../bsp-webgpu-precision.mjs';
import {directFaces} from './bsp-direct-compare.mjs';
import {compareFace} from './bsp-coverage.mjs';
import {locate} from './bsp-zone-audit.mjs';
import {readHistory,readReplayMesh} from './bsp-history.mjs';
import {retainedPair} from './bsp-v216-layers.mjs';
import {contacts,measureMesh,originalEdges} from './bsp-v217.mjs';
import {plan} from './bsp-v221.mjs';
import {trials} from './bsp-v222-trials.mjs';

const hash = b=>createHash('sha256').update(b).digest('hex');
const selected = ['151/3','299/3','151/4','299/4','272/0','237/0','309/2',
  '272/4','309/5','237/5','309/1','338/1'];
const triple = a=>Array.from({length:a.length/3},(_,i)=>Array.from(a.slice(i*3,i*3+3)));

function readTrial(dir) {
  const data = readFileSync(join(dir,'preview','diagnostic-collision.bci1'));
  const csv = readFileSync(join(dir,'preview','solid-owners.csv'));
  const {positions,indices} = decodeMesh(Uint8Array.from(data).buffer);
  const points = triple(positions), triangles = triple(indices);
  const rows = csv.toString().trim().split(/\r?\n/);
  if (rows.shift()!=='triangle,brush_ref,polygon_index' || rows.length!==triangles.length)
    throw Error('Owner count mismatch');
  const mesh = new Map();
  rows.forEach((row,i)=>{
    const [id,ref,face] = row.split(','), key = ref+'/'+face;
    if (id!==String(i) || !/^\d+,\d+,\d+$/.test(row)) throw Error('Bad owner');
    if (!mesh.has(key)) mesh.set(key,[]);
    mesh.get(key).push(triangles[i].map(j=>points[j]));
  });
  return {mesh,points,triangles,hashes:[hash(data),hash(csv)]};
}

// On the open interval require one continuous edge from each owner.
// Bevy swaps Y/Z, so the triangle direction is opposite to the UE loop.
export function compareInterval(mesh,{left:[lo,y,z],right:[hi]},native) {
  const edges = [];
  for (const [owner,tris] of mesh) for (const t of tris) for (const [i,p] of t.entries()) {
    const q = t[(i+1)%3];
    if (p[1]!==y || q[1]!==y || p[2]!==z || q[2]!==z) continue;
    const a = Math.min(p[0],q[0]), b = Math.max(p[0],q[0]);
    if (Math.min(hi,b)>Math.max(lo,a))
      edges.push({owner,forward:p[0]<q[0],full:a<=lo && b>=hi,a,b});
  }
  const match = native.length===2 && edges.length===2 && native[0].forward!==native[1].forward &&
    native.every(n=>n.full && edges.some(e=>e.full && e.owner===n.owner && e.forward!==n.forward));
  return {lo,hi,native,edges,match};
}

function planes({editable,candidate},report) {
  return selected.map(key=>{
    const [ref,face] = key.split('/').map(Number);
    const b = editable.brushes.find(b=>b.ref===ref), p = b.polygons[face];
    const op = candidate.brushes[b.orderIndex];
    if (op.ref!==ref || op.affine.slice(0,9).join()!=='1,0,0,0,1,0,0,0,1') throw Error('Non-axial pose');
    const corners = p.vertices.map(v=>v.map((x,k)=>x+op.affine[9+k]));
    const nodes = report.nodes.filter(n=>{
      const s = report.surfaces[n.surface];
      return s.ref===ref && s.face===face;
    }).map(n=>({id:n.id,plane:n.p,surface:report.surfaces[n.surface].p,
      points:n.ids.map(i=>report.positions[i])}));
    return {key,normal:p.normal,corners,nodes};
  });
}

function control({report,byKey,incomplete},mesh) {
  const pair = retainedPair(report,byKey,incomplete,mesh);
  const groups = [[pair.base],pair.peers].map(keys=>keys.flatMap(k=>mesh.get(k)));
  const [low,high] = groups.map(a=>a.flat().map(p=>p[1]));
  const minGapMM = (Math.min(...high)-Math.max(...low))*1000;
  const maxGapMM = (Math.max(...high)-Math.min(...low))*1000;
  return {...pair,minGapMM,maxGapMM,digest:hash(JSON.stringify(groups))};
}

function coverage({byKey,incomplete},mesh) {
  return Object.fromEntries(selected.map(key=>{
    if (incomplete.has(key)) throw Error('Incomplete comparison '+key);
    const a = byKey.get(key)??[], b = mesh.get(key)??[];
    const {onlyZ=0,onlyV198=0,common=0} = a.length+b.length?compareFace(a,b):{};
    return [key,{onlyModel:onlyZ,onlyTrial:onlyV198,common}];
  }));
}

export function inspect(root) {
  const preview = join(root,'original','preview');
  readReplayMesh(preview);
  const {keys,probes,request} = plan(preview), direct = directFaces();
  const native = probes.map(({point:[x,z,y]})=>{
    const p = [x*100-81920,y*100+147456,z*100];
    const solid = side=>locate(direct.report.nodes,p,side).leaf===-1;
    if (solid(true)!==solid(false)) throw Error('Ambiguous Model400 probe');
    return solid(true);
  });
  const meta = JSON.parse(readFileSync(join(root,'runs.json')));
  const result = {runs:{}};
  let intervals;
  for (const [name,refs] of Object.entries(trials)) {
    const dir = join(root,name), {changes,geometry} = meta.runs[name];
    if (changes.map(c=>c.ref).join()!==refs.join() ||
        hash(readFileSync(join(dir,'trial.bsp1')))!==geometry || existsSync(join(dir,'out')))
      throw Error('Unexpected trial '+name);
    if (name==='both' && (existsSync(join(dir,'strict-output')) ||
        !readFileSync(join(dir,'strict.log'),'utf8').trimEnd().endsWith('Error: "solid render precision loss"')))
      throw Error('Missing rejection without preview');
    const h = readHistory(dir,keys,request,probes.length,join(root,'original-roles.json'));
    const unresolved = [], differences = [];
    h.state.forEach((s,i)=>{
      if (s===-1) unresolved.push(i);
      else if (Boolean(s)!==native[i]) differences.push(i);
    });
    const {points,triangles,mesh,hashes} = readTrial(dir);
    const shared = contacts(points,triangles), {counts} = measureMesh(points,triangles,Math.fround);
    const collapsed = counts.collinear+counts.coincident, flipped = counts.reversed+counts.orthogonal;
    if (!h.log.includes('contact edges '+shared.length+',') ||
        !h.log.includes('collapsed triangles '+collapsed+'\n') ||
        !h.log.includes('reversed or orthogonal triangles '+flipped+'\n'))
      throw Error('Precision audit mismatch '+name);
    if (name==='original') {
      intervals = shared.map(c=>[c,originalEdges(direct.report,c,Number)]);
      result.planes = planes(h,direct.report);
    }
    const edges = intervals.map(([c,owners])=>compareInterval(mesh,c,owners));
    const gap = control(direct,mesh);
    if (name!=='original' && gap.digest!==result.runs.original.gap.digest) throw Error('Control moved');
    result.runs[name] = {changes,geometry,hashes,triangles:triangles.length,contacts:shared.length,
      counts,edges,gap,coverage:coverage(direct,mesh),differences,unresolved};
  }
  return result;
}

if (process.argv[1] && import.meta.url===pathToFileURL(process.argv[1]).href) {
  const [root,out,...more] = process.argv.slice(2);
  if (!out || more.length) throw Error('Expected trial root and new report path');
  writeFileSync(out,JSON.stringify(inspect(root),null,2)+'\n',{flag:'wx'});
}
