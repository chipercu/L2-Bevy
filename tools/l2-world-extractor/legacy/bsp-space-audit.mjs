import {clientFile} from "../../../scripts/client-sources.mjs";
import {bspFixture} from './bsp-research-path.mjs';
import {readFileSync} from 'node:fs';
import {createHash} from 'node:crypto';
import {pathToFileURL} from 'node:url';
import {openPackage} from './unreal-package.mjs';
import {audit} from './bsp-coordinate-audit.mjs';
import {parseLevel} from './bsp-t3d-audit.mjs';
import {readIndex,readModelTables,edgeTable} from './bsp-model400.mjs';
import {inspectZones,locate,table} from './bsp-zone-audit.mjs';

function pinned(file,hash) {
  const bytes = readFileSync(file);
  if (createHash('sha256').update(bytes).digest('hex')!==hash) throw Error('Unexpected file '+file);
  return bytes;
}

function neighbor(pkg,brushes) {
  const e = pkg.exports[1680];
  if (pkg.version!==123 || pkg.license!==23 || pkg.objectName(1681)!=='Model5' ||
      pkg.objectName(e.classRef)!=='Engine.Model' || e.size!==1351518)
    throw Error('Unexpected 17_23 model');
  const data = pkg.data.subarray(e.dataOffset,e.dataOffset+e.size);
  const c = {offset:42};
  if (readIndex(data,c)!==61) throw Error('Unexpected vector count');
  c.offset+=61*12;
  if (readIndex(data,c)!==93) throw Error('Unexpected position count');
  const positions = Array.from({length:93},()=>{
    const p = [0,4,8].map(k=>data.readFloatLE(c.offset+k));
    c.offset+=12;
    if (!p.every(Number.isFinite)) throw Error('Nonfinite point');
    return p;
  });
  if (c.offset!==1893) throw Error('Unexpected node offset');
  const result = readModelTables(data,positions,'Model5',(ref,face,material)=>{
    const actor = brushes.get(pkg.objectName(ref));
    return ref>0 && pkg.resolve(ref)?.className==='Engine.Brush' &&
      actor?.polygons[face]?.attrs.Texture===pkg.objectName(material);
  });
  edgeTable(result.polygons);
  return result;
}

function xyz(s) {
  const m = /^\(X=([-\d.]+),Y=([-\d.]+),Z=([-\d.]+)\)$/.exec(s);
  if (!m || !m.slice(1).every(x=>Number.isFinite(+x))) throw Error('Expected explicit XYZ');
  return m.slice(1).map(Number);
}

// Only the three axis-aligned subtractive boxes. Preserve face indices.
export function box(actor,ref) {
  const {fields:f,polygons} = actor;
  if (f.CsgOper!=='CSG_Subtract' || polygons.length!==6 || f.Rotation ||
      f.MainScale!=='(SheerAxis=SHEER_ZX)' || f.PostScale!==f.MainScale)
    throw Error('Unexpected subtractive box');
  const pivot = xyz(f.PrePivot), delta = xyz(f.Location).map((x,i)=>x-pivot[i]);
  const loops = polygons.map(p=>p.vertices.map(v=>v.map((x,i)=>x+delta[i])));
  const axes = [0,1,2].map(i=>[...new Set(loops.flat().map(p=>p[i]))].sort((a,b)=>a-b));
  if (axes.some(a=>a.length!==2 || !a.every(Number.isFinite))) throw Error('Expected axis-aligned box');
  const sides = loops.map(loop=>{
    const fixed = axes.flatMap((_,k)=>loop.every(p=>p[k]===loop[0][k])?[k]:[]);
    if (fixed.length!==1 || loop.length!==4 || new Set(loop.map(p=>p.join())).size!==4)
      throw Error('Invalid rectangle');
    const axis = fixed[0], value = loop[0][axis];
    const sign = value===axes[axis][0] ? 1 : -1;
    return {axis,value,sign};
  });
  if (new Set(sides.map(s=>[s.axis,s.sign].join())).size!==6) throw Error('Repeated box side');
  return {ref,axes,sides};
}

export function contains(axes,p) {
  return axes.every(([l,h],k)=>l<p[k] && p[k]<h);
}

// The observation is a change of zone and leaf. No inference of physics from a zone.
export function classify(nodes,boxes) {
  const tests = [], walls = [];
  const seen = new Set();
  for (const {ref,axes,sides} of boxes) {
    for (const [face,{axis,value,sign}] of sides.entries()) {
      // Match the whole rectangle, not just its supporting plane.
      const key = JSON.stringify([axis,value,axes.filter((_,i)=>i!==axis)]);
      if (seen.has(key)) continue;
      seen.add(key);
      const sample = axes.map(([l,h])=>l+(h-l)/4);
      sample[axis] = value;
      const pair = [-1,1].map(direction=>{
        const p = sample.slice();
        p[axis] += direction*sign;
        const hit = locate(nodes,p,true);
        const inside = boxes.some(b=>contains(b.axes,p));
        const open = hit.zone!==0 && hit.leaf>=0;
        if (!open && (hit.zone!==0 || hit.leaf!==-1)) throw Error('Ambiguous zone/leaf');
        return {p,...hit,inside,open};
      });
      tests.push(...pair);
      walls.push({ref,face,axis,value,sign,shared:pair[0].inside,pair});
    }
  }
  const mismatches = predict=>tests.filter(t=>predict(t)!==t.open).length;
  return {walls,points:tests.length,errors:{
    empty:mismatches(()=>true),filled:mismatches(t=>t.inside),
    mainOnly:mismatches(t=>contains(boxes[0].axes,t.p)),
  }};
}

function actorCheck(text,rows,nodes,leaves) {
  const block = text.match(/^Begin Actor Class=SkyZoneInfo Name=SkyZoneInfo0\r?$.*?^End Actor/ms)?.[0];
  const location = xyz(/^    Location=(.+)$/m.exec(block)?.[1]);
  const region = /^    Region=\(Zone=SkyZoneInfo'17_2[23]\.SkyZoneInfo0',iLeaf=(\d+),ZoneNumber=(\d+)\)/m.exec(block);
  const hit = locate(nodes,location.map(Math.fround),true);
  if (!region || hit.leaf!==+region[1] || hit.zone!==+region[2] ||
      rows[hit.zone]?.name!=='SkyZoneInfo0' || leaves.get(hit.leaf)!==hit.zone)
    throw Error('Sky actor disagrees with stored leaves');
  return {hit,location:location.map(Math.fround)};
}

// Probe both sides of each saved node loop, independently of the repaired
// solid produced by V198. The zone query cannot prove collision behaviour.
function sampleSkyDetail(tree,ref,skyZone,onLoop) {
  let tested = 0, skyOnBothSides = 0;
  const leaves = new Set();
  for (const [i,poly] of tree.polygons.entries()) {
    if (poly.ref!==ref) continue;
    const {p} = tree.nodes[i];
    const center = [0,1,2].map(k=>poly.ids.reduce((s,id)=>s+tree.positions[id][k],0)/poly.ids.length);
    const residual = center.reduce((s,x,k)=>s+x*p[k],-p[3]);
    const points = [-0.125,0.125].map(offset=>{
      const point = center.map((x,k)=>Math.fround(x+(offset-residual)*p[k]));
      if (point.reduce((s,x,k)=>s+x*p[k],-p[3])*offset<=0) throw Error('Probe crossed plane');
      return point;
    });
    const hits = points.map(point=>{
      const hit = locate(tree.nodes,point,true);
      leaves.add(hit.leaf);
      return hit;
    });
    onLoop?.({face:poly.face,loop:poly.ids.map(id=>tree.positions[id]),points,hits});
    tested++;
    if (hits.every(h=>h.zone===skyZone && h.leaf>=0)) skyOnBothSides++;
  }
  if (!tested) throw Error('No detail nodes');
  return {tested,skyOnBothSides,distinctLeaves:leaves.size};
}

export function inspect(second,{onLoop,onTree}={}) {
  const map = second?clientFile("Maps/17_23.unr"):clientFile("Maps/17_22.unr");
  const model = second?'Model5':'Model400';
  if (second) pinned(map,'04523530e178b8300a0c7c07b3d4d484611892588e11379c5b29d0ebb17a4462');
  const text = (second ?
    pinned(bspFixture('v199/neighbor/myLevel.t3d'),'7d922c9deaf3b6f49bac2d3604d85e5d3378dff5f727033e198fac28e2261c69') :
    pinned(bspFixture('v199/out/myLevel.t3d'),'093fa0ca9c1e00d0bcf83562fef3e0054696a8e5308827363a784e97b391ebe7')).toString('latin1');
  const brushes = new Map(parseLevel(text).filter(a=>a.type==='Brush').map(a=>[a.name,a]));
  const pkg = openPackage(map);
  let tree;
  if (second) tree = neighbor(pkg,brushes);
  else audit(map,'bsp-v188-test2.bundle',undefined,t=>{tree=t;});
  const {data,nodes,surfaces} = tree;
  const rows = table(data,pkg,model);
  const {leaves} = inspectZones(nodes,surfaces,rows);
  const {hit:sky,location} = actorCheck(text,rows,nodes,leaves);
  onTree?.(tree,brushes.get('Brush279'),location);
  const refs = second?[10,12,11]:[125,222,170];
  const boxes = refs.map(ref=>box(brushes.get(pkg.objectName(ref)),ref));
  const probes = classify(nodes,boxes);
  const brush279 = second?6:78;
  if (pkg.objectName(brush279)!=='Brush279') throw Error('Unexpected detail owner');
  const detail = sampleSkyDetail(tree,brush279,sky.zone,onLoop);
  const owners = new Set();
  const groups = new Map();
  for (const n of nodes) {
    const {ref,face,word,material} = surfaces[n.surface];
    const actor = brushes.get(pkg.objectName(ref));
    const side = boxes.find(b=>b.ref===ref)?.sides[face];
    if (!side && actor?.name!=='Brush279' && actor?.name!=='Brush281') continue;
    if (side) {
      owners.add(ref+'/'+face);
      const {axis,value,sign} = side;
      if (n.p[axis]!==sign || n.p[3]!==value*sign || n.p.slice(0,3).some((x,i)=>i!==axis && x!==0))
        throw Error('Mismatched inward plane');
    }
    const key = [ref,word,n.byte,...n.pair,material].join();
    if (!groups.has(key)) groups.set(key,{ref,actor:actor.name,material:pkg.objectName(material),
      word:word.toString(16),byte:n.byte,zones:n.pair,faces:new Set(),nodes:0});
    const group = groups.get(key);
    group.nodes++;
    group.faces.add(face);
  }
  if (probes.points!==34 || owners.size!==16 ||
      probes.walls.some(w=>owners.has(w.ref+'/'+w.face)===w.shared))
    throw Error('Unexpected exterior owners');
  return {map,model,nodes:nodes.length,surfaces:surfaces.length,leaves:leaves.size,detail,
    sky,groups:[...groups.values()].map(g=>({...g,faces:[...g.faces].sort((a,b)=>a-b)})),probes};
}

if (process.argv[1] && import.meta.url===pathToFileURL(process.argv[1]).href) {
  const reports = [inspect(false),inspect(true)];
  console.log(JSON.stringify(reports,null,2));
}
