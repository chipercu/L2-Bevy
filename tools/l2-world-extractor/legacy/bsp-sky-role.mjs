// Diagnostic only. Compare two pinned 17_22 replays against the V204 probes.
import {readFileSync} from 'node:fs';
import {join} from 'node:path';
import {createHash} from 'node:crypto';
import {pathToFileURL} from 'node:url';
import {decodeMesh} from '../../bsp-webgpu-precision.mjs';
import {inspect} from './bsp-space-audit.mjs';
import {locate} from './bsp-zone-audit.mjs';
import {compareFace} from './bsp-coverage.mjs';

const capped = [
  'e7f414dd4b6c5294fe3d2e0a9b83f8e6f2cb6c86430f634fa581447d2e05861c',
  'f5c15fdb6d3e46c1474631babbf43ec72f25813f0b308e54fb551b40c04dc07f',
  '7572b63953383cd04d418c4ed93c00302771c73c3f7473c6afb1dc379a639cff',
];
const open = [
  '886461c4ddd391ffd3d5c03f91830f9919fc974083aad0c4e781c1b2ddd7792a',
  '497b9da90592c2873b1749734e3cd1c93ab693d5e17dcfd91cd75f2205b128bd',
  'b3000b71354230e91eab25e0e4bf69186cd350bace03de9efcf26f0155f5214b',
];

function replay(directory,hashes) {
  const [bytes,owners,sheets] = ['diagnostic-collision.bci1','solid-owners.csv','surface-triangles.csv']
    .map((file,i)=>{
      const data = readFileSync(join(directory,file));
      if (createHash('sha256').update(data).digest('hex')!==hashes[i]) throw Error('Unexpected '+file);
      return data;
    });
  const {positions,indices} = decodeMesh(Uint8Array.from(bytes).buffer);
  const otherSolid = [], otherSheets = [], solid = [], surface = [];
  const rows = owners.toString().trim().split(/\r?\n/).slice(1);
  if (rows.length*3!==indices.length) throw Error('Owner count mismatch');
  for (const [i,row] of rows.entries()) {
    const [id,ref,face] = row.split(',').map(Number);
    if (id!==i) throw Error('Owner order mismatch');
    const tri = [0,1,2].map(j=>{
      const k=3*indices[3*i+j];
      return Array.from(positions.subarray(k,k+3));
    });
    if (ref===78) solid.push({face,tri});
    else otherSolid.push(JSON.stringify([ref,face,tri]));
  }
  for (const row of sheets.toString().trim().split(/\r?\n/).slice(1)) {
    if (!row.startsWith('78,')) {
      otherSheets.push(row);
      continue;
    }
    const [,face,material,flags,...coords] = row.split(',');
    if (material!=='-62' || flags!=='00400108' || coords.length!==9)
      throw Error('Unexpected sky surface');
    surface.push({face:Number(face),tri:[0,3,6].map(k=>coords.slice(k,k+3).map(Number))});
  }
  return {otherSolid:otherSolid.sort(),otherSheets:otherSheets.sort(),solid,surface};
}

const dot = (a,b)=>a.reduce((s,x,i)=>s+x*b[i],0);
const cross = ([x,y,z],[u,v,w])=>[y*w-z*v,z*u-x*w,x*v-y*u];

// Signed solid angle of a closed oriented mesh. Refuse ambiguous results.
// This measures volume membership, not blocking behaviour in Salvation.
export function enclosed(tris,point) {
  let angle = 0;
  for (const tri of tris) {
    const [a,b,c] = tri.map(v=>{
      const d = v.map((x,i)=>x-point[i]);
      const length = Math.hypot(...d);
      if (!length) throw Error('Probe on vertex');
      return d.map(x=>x/length);
    });
    angle += 2*Math.atan2(dot(a,cross(b,c)),1+dot(a,b)+dot(b,c)+dot(c,a));
  }
  const winding = Math.abs(angle)/(4*Math.PI);
  if (winding<1e-7) return false;
  if (Math.abs(winding-1)<1e-7) return true;
  throw Error('Ambiguous winding');
}

function measure(groups) {
  let common=0, onlyModel=0, onlyReplay=0, maxDepth=0;
  for (const g of groups.values()) {
    const r = compareFace(g.original,g.surface);
    common+=r.common;
    onlyModel+=r.onlyZ;
    onlyReplay+=r.onlyV198;
    maxDepth=Math.max(maxDepth,r.depth);
  }
  return {common,onlyModel,onlyReplay,maxDepth};
}

// Use the cap triangle centres, not the original side-face samples.
// Both maps share the same sky brush placement. Probe in world UE units.
function capProbes(cap,closed,nodes,origin,zone) {
  let opposite=0, bothSky=0, sameLeaf=0;
  for (const tri of cap) {
    if (!tri.every(p=>p[1]===tri[0][1])) throw Error('Expected horizontal cap');
    const [x,y,z] = [0,1,2].map(k=>tri.reduce((s,p)=>s+p[k],0)/3);
    const hits = [-0.125,0.125].map(offset=>{
      const point = [x,z,y].map((v,k)=>Math.fround(v*100+origin[k]+(k===2?offset:0)));
      const [a,b,c] = point.map((v,k)=>(v-origin[k])/100);
      if ((c-y)*offset<=0) throw Error('Rounded cap probe');
      return {...locate(nodes,point,true),inside:enclosed(closed,[a,c,b])};
    });
    if (hits[0].inside && !hits[1].inside) opposite++;
    if (hits.every(h=>h.zone===zone && h.leaf>=0)) {
      bothSky++;
      if (hits[0].leaf===hits[1].leaf) sameLeaf++;
    }
  }
  return {tested:cap.length,opposite,bothSky,sameLeaf};
}

export function compareRoles(cappedDir,openDir) {
  const a = replay(cappedDir,capped), b = replay(openDir,open);
  for (const key of ['otherSolid','otherSheets']) {
    if (a[key].length!==b[key].length || a[key].some((x,i)=>x!==b[key][i]))
      throw Error('Changed non-sky triangles: '+key);
  }
  if (a.surface.length || b.solid.length) throw Error('Unexpected sky role');
  const keys = rows=>rows.map(t=>JSON.stringify(t)).sort();
  const retained = keys(a.solid.filter(t=>t.face!==54)), sheets = keys(b.surface);
  if (retained.length!==sheets.length || retained.some((x,i)=>x!==sheets[i]))
    throw Error('Original sky triangles changed');
  const json = name=>JSON.parse(readFileSync(join('bsp-v188-test2.bundle',name)));
  const {origin} = json('candidate.json');
  const {polygons} = json('editable.json').brushes.find(b=>b.ref===78);
  const regional = p=>{
    const [x,y,z] = p.map((v,k)=>(v-origin[k])/100);
    return [x,z,y];
  };
  const cap = a.solid.filter(t=>t.face===54).map(t=>t.tri);
  const closed = a.solid.map(t=>t.tri);
  let referenceBrush;
  const reports = [false,true].map(second=>{
    const loops = [];
    let nodes,skyActorInside;
    const {model,sky} = inspect(second,{
      onLoop:loop=>loops.push(loop),
      onTree(tree,actor,location) {
        const fields = ['Location','PrePivot','MainScale','PostScale','Rotation','CsgOper','PolyFlags'];
        const geometry = JSON.stringify([fields.map(k=>actor.fields[k]),actor.polygons]);
        if (!second) referenceBrush = geometry;
        if (referenceBrush!==geometry) throw Error('Brush279 differs across exports');
        nodes = tree.nodes;
        skyActorInside = enclosed(closed,regional(location));
      },
    });
    // The saved model merges several source triangles per planar patch.
    // For this brush only, group by direction and independently bound depth.
    const groups = new Map();
    const group = face=>{
      const key = polygons[face].normal.map(x=>Math.round(x*1e5)).join();
      if (!groups.has(key)) groups.set(key,{original:[],surface:[]});
      return groups.get(key);
    };
    for (const {face,tri} of b.surface) group(face).surface.push(tri);
    let bothSky=0, opposite=0, inside=0;
    for (const {face,loop,points,hits} of loops) {
      const vertices = loop.map(regional);
      for (let i=2;i<loop.length;i++) group(face).original.push([vertices[0],vertices[i-1],vertices[i]]);
      const sides = points.map(p=>enclosed(closed,regional(p)));
      if (sides[0]!==sides[1]) opposite++;
      inside+=sides.filter(Boolean).length;
      if (hits.every(h=>h.zone===sky.zone && h.leaf>=0)) bothSky++;
    }
    if (groups.size!==19) throw Error('Unexpected direction count');
    const surface = measure(groups);
    if (surface.maxDepth>0.001) throw Error('Nonplanar patch');
    const capTests = capProbes(cap,closed,nodes,origin,sky.zone);
    return {model,nodes:loops.length,bothSky,opposite,inside,skyActorInside,surface,capTests};
  });
  return {otherSolid:a.otherSolid.length,otherSheets:a.otherSheets.length,
    closed:closed.length,cap:cap.length,capArea:compareFace([],cap).onlyV198,
    surface:b.surface.length,sourceFaces:new Set(b.surface.map(t=>t.face)).size,reports};
}

if (process.argv[1] && import.meta.url===pathToFileURL(process.argv[1]).href) {
  const [a,b,...extra] = process.argv.slice(2);
  if (!b || extra.length) throw Error('Expected capped and surface visual-preview directories');
  console.log(JSON.stringify(compareRoles(a,b),null,2));
}
