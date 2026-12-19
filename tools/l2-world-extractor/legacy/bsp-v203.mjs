import {clientFile} from "../../../scripts/client-sources.mjs";
// Private 17_22 audit, run from repository root.
import {bspFixture} from './bsp-research-path.mjs';
import {readFileSync,writeFileSync} from 'node:fs';
import {join} from 'node:path';
import {createHash} from 'node:crypto';
import {decodeMesh} from '../../bsp-webgpu-precision.mjs';
import {audit} from './bsp-coordinate-audit.mjs';
import {encodePreview} from './bsp-zone-preview.mjs';
import {inspectZones,table} from './bsp-zone-audit.mjs';
import {openPackage} from './unreal-package.mjs';
import {compareFace} from './bsp-coverage.mjs';
import {compareDirect} from './bsp-direct-compare.mjs';
import {contactEdges,sectionView} from './bsp-sections.mjs';
import {isolatedRegion,layerOverlap} from './bsp-v203-regions.mjs';

const [preview,out,mode] = process.argv.slice(2);
if (mode && !['--direct','--localize'].includes(mode)) throw Error('Unexpected mode');
if (!out) throw Error('Expected replay visual-preview directory and new JSON path');
const bundle='bsp-v188-test2.bundle', map=clientFile("Maps/17_22.unr");
const verified=bspFixture('bsp-v198-verified'), installed='assets/world/bsp/visual-preview';
const json = path=>JSON.parse(readFileSync(path));
const collision = 'diagnostic-collision.bci1';
const original = readFileSync(join(verified,'visual-preview',collision));
if (createHash('sha256').update(original).digest('hex') !==
    'e7f414dd4b6c5294fe3d2e0a9b83f8e6f2cb6c86430f634fa581447d2e05861c' ||
    !original.equals(readFileSync(join(preview,collision)))) throw Error('V198 mismatch');
const {positions,indices} = decodeMesh(Uint8Array.from(original).buffer);
const csv = readFileSync(join(preview,'solid-owners.csv'));
if (createHash('sha256').update(csv).digest('hex') !==
    'f5c15fdb6d3e46c1474631babbf43ec72f25813f0b308e54fb551b40c04dc07f')
  throw Error('Unexpected replay owners');
const rows = csv.toString().trim().split(/\r?\n/);
if (rows.shift()!=='triangle,brush_ref,polygon_index' || rows.length!==9548 ||
    indices.length!==rows.length*3) throw Error('Owner count mismatch');

let tree;
audit(map,bundle,undefined,t=>{tree=t;});
const {portals} = inspectZones(tree.nodes,tree.surfaces,table(tree.data,openPackage(map)));
if (!encodePreview(tree,portals).equals(readFileSync(join(installed,'zones.bzp1'))))
  throw Error('Installed Z mismatch');
const candidate = json(join(bundle,'candidate.json'));
const {origin} = candidate;
const roleBytes = readFileSync(join(verified,'roles.candidate.json'));
if (createHash('sha256').update(roleBytes).digest('hex') !==
    '0b6757c4082974879f821b0e802ead0b688f983540bbf676c6c542fe72c92ee8')
  throw Error('Unexpected roles');
const roles = new Map(JSON.parse(roleBytes).brushes.map(b=>[b.ref,b.role]));
const editable = json(join(bundle,'editable.json'));
const sources = new Map(editable.brushes.map(b=>[b.ref,b.polygons.length]));
const faces = new Map();
function group(ref,face) {
  const cap = ref===78 && face===54;
  if (!roles.has(ref) || !Number.isInteger(face) || face<0 || !(cap || face<sources.get(ref)))
    throw Error('Unknown source '+[ref,face]);
  const key = [ref,face].join('/');
  if (!faces.has(key)) faces.set(key,{ref,face,role:roles.get(ref),cap,z:[],v:[],portals:0});
  return faces.get(key);
}
const ids = new Set(portals.map(p=>p.id));
for (const [id,p] of tree.polygons.entries()) {
  const g = group(p.ref,p.face);
  const loop = p.ids.map(i=>{
    const [x,y,z] = tree.positions[i].map((x,k)=>(x-origin[k])/100);
    return [x,z,y];
  });
  for (let i=2;i<loop.length;i++) g.z.push([loop[0],loop[i-1],loop[i]]);
  if (ids.has(id)) g.portals += loop.length-2;
}
for (const [i,row] of rows.entries()) {
  const [id,ref,face,...extra] = row.split(',').map(Number);
  const g = group(ref,face);
  if (extra.length || i!==id || g.role!=='solid') throw Error('Invalid owner '+row);
  g.v.push([0,1,2].map(j=>{
    const k = indices[3*i+j]*3;
    return Array.from(positions.slice(k,k+3));
  }));
}
const results = [];
for (const {ref,face,role,z,v,portals,cap} of faces.values()) {
  const metrics = role==='solid' ? compareFace(z,v) : {z:z.length};
  results.push({ref,face,role,portals,cap,...metrics});
}
const sum = (list,k)=>list.reduce((n,f)=>n+f[k],0);
if (sum(results,'z')!==7384 || sum(results,'portals')!==59) throw Error('Unexpected Z counts');
const shell = results.filter(f=>f.ref===125);
const solids = results.filter(f=>f.role==='solid' && f.ref!==125);
const vertices = [...faces.values()].flatMap(g=>g.v.flat());
const vBounds = [Math.min,Math.max].map(fn=>[0,1,2].map(k=>fn(...vertices.map(p=>p[k]))));
for (const f of solids.filter(f=>!f.v198)) {
  // A disjoint box rules out even a reassignment to a different source face.
  f.outsideV198 = vBounds[0].some((lo,k)=>lo>f.zBounds[1][k] || vBounds[1][k]<f.zBounds[0][k]);
}
const summary = {faces:results.length,shellTriangles:sum(shell,'z'),vBounds,
  solidFaces:solids.length,zSolid:sum(solids,'z'),
  sameProjectionDifferentCount:solids.filter(f=>f.z && f.v198 && f.z!==f.v198 &&
    f.onlyZ+f.onlyV198<1e-8 && f.depth<1e-8).length,
  zOnlyFaces:solids.filter(f=>!f.v198).length,vOnlyFaces:solids.filter(f=>!f.z).length,
  ...Object.fromEntries(['onlyZ','onlyV198','common'].map(k=>[k,sum(solids,k)]))};
console.log(summary);
const contacts = [];
// Regional metres from the independently checked V198 contact log.
for (const [refs,line,width] of [
  [[151,299],[22.61,26.27,-28.91,23.96],4],
  [[272,309],[12.249922332763672,12.250077514609279,-30.26,78.85984375],0.0006],
]) {
  const group = [...faces.values()].filter(g=>refs.includes(g.ref));
  const z=group.flatMap(g=>g.z), v=group.flatMap(g=>g.v);
  contacts.push({refs,line,z:contactEdges(z,line),v:contactEdges(v,line)});
  writeFileSync(out+'.'+refs.join('-')+'.svg',sectionView(z,v,line,width),{flag:'wx'});
}
const isolated = isolatedRegion(tree,editable,candidate,roles,faces);
const base = '369/4', others = ['169/5','304/5','246/5','239/5'];
const layers = {base,others,...layerOverlap(faces.get(base),others.flatMap(key=>faces.get(key).v))};
const direct = mode ? compareDirect(faces,origin,mode==='--localize'?candidate.brushes:null) : undefined;
writeFileSync(out,JSON.stringify({summary,contacts,isolated,layers,results,direct},null,2),{flag:'wx'});
