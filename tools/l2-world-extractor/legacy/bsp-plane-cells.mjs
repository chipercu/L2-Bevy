// Diagnostic only. Offsets relative to the four pinned model exports.
// The meaning of these records for UE2 gameplay is not established.
import {readIndex} from './bsp-model400.mjs';

const layouts = new Map([
  ['Entry',[1142,24,5,60,1510]],
  ['SkyLevel',[2164,49,6,60,2557]],
  ['Model5',[11359,1924,32,114,12620]],
  ['Model400',[527442,1072,1122,10022,595587]],
]);
const front = 0x40000000;

// Reconstruct terminal paths independently of the stored lists. Coplanar
// siblings belong to the surface tree, not to the point-query traversal.
export function terminalPaths(nodes) {
  const paths = new Map(), stack = [[0,[]]], seen = new Set();
  while (stack.length) {
    const [id,path] = stack.pop();
    if (!nodes[id] || seen.has(id)) throw Error('Invalid point-query tree');
    seen.add(id);
    const {links,leaves,pair} = nodes[id];
    for (const side of [0,1]) {
      const next = [...path,id+side*front];
      if (links[side]!==-1) stack.push([links[side],next]);
      else if (leaves[side]===-1) {
        if (side!==0 || pair[side]!==0) throw Error('Unexpected terminal branch');
        paths.set(id,next);
      } else if (leaves[side]<0 || pair[side]===0) throw Error('Unexpected open leaf');
    }
  }
  return paths;
}

export function readCells(name,{data,nodes,planeOffsets}) {
  const layout = layouts.get(name);
  if (!layout) throw Error('Unknown plane table');
  const [offset,ref,count,words,end] = layout, c = {offset};
  if (end>data.length || readIndex(data,c)!==ref || readIndex(data,c)!==count)
    throw Error('Unexpected plane table prefix');
  c.offset+=25*count;
  if (readIndex(data,c)!==words || c.offset+4*words!==end)
    throw Error('Unexpected plane word range');
  const start = c.offset, paths = terminalPaths(nodes), byOffset = new Map();
  for (const [id,at] of planeOffsets.entries()) {
    if (at===-1 && !paths.has(id)) continue;
    if (at<0 || at>=words || byOffset.has(at) || !paths.has(id))
      throw Error('Invalid terminal plane offset');
    byOffset.set(at,id);
  }
  const cells = [];
  while (c.offset<end) {
    const at = (c.offset-start)/4, id = byOffset.get(at), path = paths.get(id);
    if (!path) throw Error('Unreferenced plane record');
    const planes = [];
    let last = -1;
    for (;;) {
      if (c.offset+28>end) throw Error('Truncated plane record');
      const code = data.readInt32LE(c.offset);
      c.offset+=4;
      if (code===-1) break;
      last = path.indexOf(code,last+1);
      if (last<0) throw Error('Plane outside ordered path');
      planes.push({node:code%front,side:Math.floor(code/front)});
    }
    if (planes.at(-1)?.node!==id) throw Error('Missing terminal plane');
    const bounds = Array.from({length:6},(_,k)=>data.readFloatLE(c.offset+4*k));
    c.offset+=24;
    if (!bounds.every(Number.isFinite) || bounds.slice(0,3).some((x,k)=>x>bounds[k+3]))
      throw Error('Invalid plane bounds');
    cells.push({at,id,planes,bounds});
  }
  if (cells.length!==paths.size || cells.length!==byOffset.size) throw Error('Missing terminal record');
  return cells;
}

// Use only on the axial V216 controls, strictly away from partition planes.
export function checkPoint(nodes,cells,point,open) {
  const matches = cells.filter(({planes})=>planes.every(({node,side})=>{
    const [a,b,c,w] = nodes[node].p;
    const d = a*point[0]+b*point[1]+c*point[2]-w;
    if (!Number.isFinite(d) || !d) throw Error('Invalid control point');
    return Number(d>0)===side;
  }));
  if (matches.length!==Number(!open) || matches.some(({bounds})=>
    point.some((x,k)=>x<bounds[k] || x>bounds[k+3]))) throw Error('Control volume mismatch');
}

// One common binary grid represents every f32 and the f64 observations
// used here. Clip at exact rational roots. Round only for the report.
const scale = 2**149;
function grid(x) {
  if (!Number.isInteger(x*scale)) throw Error('Coordinate outside diagnostic grid');
  return BigInt(x*scale);
}
const compare = ([a,b],[c,d])=>a*d-b*c;
const value = ([a,b])=>Number(a)/Number(b);
const width = ([a,b],[c,d])=>Number(c*b-a*d)/Number(b*d);

// Limit for (x,y+t*dy,z+t*dz), t -> 0+. Isolated cuts and endpoints
// are excluded. A line tied even in the transverse direction is ambiguous.
export function traceSection(nodes,cells,left,right,[dy,dz],onAxialPlane) {
  if (!(left[0]<right[0]) || left[1]!==right[1] || left[2]!==right[2])
    throw Error('Expected increasing axial segment');
  const [,y,z] = left.map(grid), unit = BigInt(scale);
  const range = [[grid(left[0]),unit],[grid(right[0]),unit]];
  const cuts = nodes.map(({p},id)=>{
    const [a,b,c,w] = p.map(grid), k = b*y+c*z-w*unit;
    if (a===0n) {
      if (k===0n) onAxialPlane?.(id);
      const d = k || b*grid(dy)+c*grid(dz);
      return {side:d===0n?null:Number(d>0n)};
    }
    return {root:a>0n?[-k,a*unit,id]:[k,-a*unit,id],upper:Number(a>0n)};
  });
  function clip([lo,hi],{node,side}) {
    const cut = cuts[node];
    if (cut.side===null) throw Error('Ambiguous transverse direction');
    if (!cut.root) return cut.side===side?[lo,hi]:null;
    if (side===cut.upper) {
      if (compare(lo,cut.root)<0n) lo = cut.root;
    } else if (compare(hi,cut.root)>0n) hi = cut.root;
    return compare(lo,hi)<0n?[lo,hi]:null;
  }
  const spans = [];
  function walk(node,interval) {
    const {links,leaves} = nodes[node];
    for (const side of [0,1]) {
      const part = clip(interval,{node,side});
      if (!part) continue;
      if (links[side]===-1) spans.push({node,leaf:leaves[side],part});
      else walk(links[side],part);
    }
  }
  walk(0,range);
  // Clip every stored cell separately, without using the traversal or
  // rounded bounding boxes. Missing, extra and overlapping cells all fail.
  const found = new Map();
  for (const {id,planes} of cells) {
    let part = range;
    for (const plane of planes) {
      part = clip(part,plane);
      if (!part) break;
    }
    if (part) {
      if (found.has(id)) throw Error('Duplicate volume');
      found.set(id,part);
    }
  }
  for (const {node,leaf,part} of spans) if (leaf===-1) {
    const stored = found.get(node);
    if (!stored || part.some((x,i)=>compare(x,stored[i])!==0n)) throw Error('Volume interval mismatch');
    found.delete(node);
  }
  if (found.size) throw Error('Extra volume interval');
  return spans.map(({node,leaf,part})=>({node,leaf,xUE:part.map(value),
    cutNodes:part.map(x=>x[2]??null),lengthMM:10*width(...part)}))
    .sort((a,b)=>a.xUE[0]-b.xUE[0]);
}
