// Private comparison of the V198 indexed contact fans with UE2 plane records.
import {writeFileSync} from 'node:fs';
import {pathToFileURL} from 'node:url';
import {extract} from './bsp-direct.mjs';
import {readReplayMesh} from './bsp-history.mjs';
import {readCells,checkPoint,traceSection} from './bsp-plane-cells.mjs';
import {inspectControl} from './bsp-v216-controls.mjs';
import {contacts} from './bsp-v217.mjs';

function describe(cells) {
  return {records:cells.length,planes:cells.reduce((n,c)=>n+c.planes.length,0)};
}

export function checkControls(dir) {
  return ['Entry','SkyLevel'].map(name=>{
    let table;
    const {grid} = inspectControl(dir,name,tree=>{
      const cells = readCells(name,tree);
      table = describe(cells);
      return (point,open)=>checkPoint(tree.nodes,cells,point,open);
    });
    return {name,...table,probes:grid.count,open:grid.open};
  });
}

// Each paired index edge bounds a sector selected as occupied by the
// V198 compiler. Compare one interior direction per sector in UE Y,Z order.
export function directions(points,owners,{left,hits}) {
  const rays = hits.map(({a,b,id,third})=>{
    const y = points[third][2]-left[2], z = points[third][1]-left[1];
    if (!Math.hypot(y,z)) throw Error('Collapsed transverse ray');
    return {angle:Math.atan2(z,y),edge:[Math.min(a,b),Math.max(a,b)].join('/'),owner:owners[id],id};
  }).sort((a,b)=>a.angle-b.angle);
  const rows = rays.map((ray,i)=>{
    const next = rays[(i+1)%rays.length];
    const angle = next.angle+(i+1===rays.length?2*Math.PI:0)-ray.angle;
    const mid = ray.angle+angle/2;
    if (!(angle>0 && ray.angle<mid && mid<ray.angle+angle)) throw Error('Ambiguous contact angle');
    return {owners:[ray.owner,next.owner],triangles:[ray.id,next.id],paired:ray.edge===next.edge,
      angle,direction:[Math.cos(mid),Math.sin(mid)]};
  });
  if (rows.length!==4 || rows.some((r,i)=>r.paired===rows[(i+1)%4].paired))
    throw Error('Expected alternating contact pairs');
  return rows;
}

// Negative X throughout both contacts. Increasing the bit pattern by one
// moves to the previous f32 on this half of the number line.
export function interiorSamples(lo,hi) {
  if (!(lo<hi && hi<0 && Number.isFinite(Math.fround(lo)) && Math.fround(hi)<0))
    throw Error('Expected finite negative X interval');
  const f = new Float32Array(1), bits = new Uint32Array(f.buffer);
  f[0] = lo;
  const first = bits[0]-Number(f[0]<=lo);
  f[0] = hi;
  const last = bits[0]+Number(f[0]>=hi);
  return Math.max(0,first-last+1);
}

// On these three lines every plane containing the whole line is axial.
// Other planes can only change the limit at isolated X coordinates.
// Thus the four open quadrants exhaust the transverse signs in Model400.
function quadrants(nodes,cells,left,right) {
  const axial = new Set();
  function check(id) {
    const [,b,c] = nodes[id].p;
    if ((b===0)===(c===0)) throw Error('Non-axial transverse partition');
    axial.add(id);
  }
  const rows = [[1,1],[-1,1],[-1,-1],[1,-1]].map(direction=>{
    const spans = traceSection(nodes,cells,left,right,direction,check);
    const changes = [];
    for (const [i,s] of spans.entries()) {
      if (!(s.xUE[0]<s.xUE[1])) throw Error('Interval lost in report coordinates');
      const volume = s.leaf===-1;
      if (!i || changes.at(-1).volume!==volume)
        changes.push({xUE:s.xUE[0],cut:s.cutNodes[0],volume});
    }
    for (const [i,c] of changes.entries())
      c.interiorF32 = interiorSamples(c.xUE,changes[i+1]?.xUE??right[0]);
    return {direction,changes};
  });
  return {axial:[...axial],rows};
}

export function compareContacts(preview) {
  const tables = {};
  let cells, nodes;
  const inspect = (name,tree)=>{
    const records = readCells(name,tree);
    tables[name] = describe(records);
    if (name==='Model400') {
      cells = records;
      nodes = tree.nodes;
    }
  };
  extract('17_23',undefined,inspect);
  const {report:{origin,surfaces}} = extract('17_22',undefined,inspect);
  const {positions,indices,owners} = readReplayMesh(preview);
  const points = Array.from({length:positions.length/3},(_,i)=>Array.from(positions.slice(3*i,3*i+3)));
  const triangles = owners.map((_,i)=>Array.from(indices.slice(3*i,3*i+3)));
  const world = ([x,y,z])=>[x,z,y].map((v,k)=>v*100+origin[k]);
  const segments = contacts(points,triangles).map(contact=>{
    const left = world(contact.left), right = world(contact.right);
    const sectors = directions(points,owners,contact).map(row=>{
      const spans = traceSection(nodes,cells,left,right,row.direction);
      const differentMM = spans.reduce((s,p)=>s+((p.leaf===-1)!==row.paired?p.lengthMM:0),0);
      return {...row,spans,differentMM};
    });
    const section = quadrants(nodes,cells,left,right);
    const ids = new Set([...section.axial,...section.rows.flatMap(r=>r.changes.map(c=>c.cut))]);
    ids.delete(null);
    const planes = [...ids].map(id=>{
      const {ref,face} = surfaces[nodes[id].surface];
      return {id,owner:ref+'/'+face,p:nodes[id].p};
    });
    return {left,right,lengthMM:(right[0]-left[0])*10,sectors,section,planes};
  });
  return {tables,segments};
}

if (process.argv[1] && import.meta.url===pathToFileURL(process.argv[1]).href) {
  const [controls,preview,out,...extra] = process.argv.slice(2);
  if (!out || extra.length) throw Error('Expected V216 controls, V198 visual-preview and new JSON path');
  const result = {controls:checkControls(controls),...compareContacts(preview)};
  writeFileSync(out,JSON.stringify(result,null,2)+'\n',{flag:'wx'});
  console.log(result.controls,result.tables);
  for (const {lengthMM,sectors} of result.segments)
    console.log(lengthMM,sectors.map(s=>[s.owners.join(' '),s.paired,s.differentMM]));
}
