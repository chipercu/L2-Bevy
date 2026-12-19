// Saved control levels only. Do not infer collision from zones or leaf indices.
import {createHash} from 'node:crypto';
import {readFileSync} from 'node:fs';
import {join} from 'node:path';
import {readIndex,readModelTables} from './bsp-model400.mjs';
import {box,contains} from './bsp-space-audit.mjs';
import {parseLevel} from './bsp-t3d-audit.mjs';
import {locate} from './bsp-zone-audit.mjs';
import {openPackage} from './unreal-package.mjs';
import {checkedLevel} from './bsp-v209.mjs';

const controls = {
  Entry:{model:'Model1',ref:27,version:127,license:39,vectors:6,points:8,
    map:'536d206f1519f5d0fec2b3aa89d6ee1694a1b5d9f0022cbb5108ef4f05cc8ef1',
    level:'dbd711f6e5fe5cafc47caa3afb01b0cd8b24654faa06ec01289badd77f174fd2'},
  SkyLevel:{model:'Model29',ref:33,version:131,license:40,vectors:18,points:25,
    map:'d7d047aef6e676f4e10f179b50e6ebf1c5dffebbdadb878668cf23668733013b',
    level:'b11b0e3773f1fb74b5e0ad77283d49d47367fea094f97c8c34d849f571844224'},
};

function pinned(path,hash) {
  const bytes = readFileSync(path);
  if (createHash('sha256').update(bytes).digest('hex')!==hash) throw Error('Unexpected '+path);
  return bytes;
}

// Test the zero-component hypothesis for this dialect against saved corners.
export function components(text='()') {
  if (!/^\(.*\)$/.test(text)) throw Error('Invalid vector');
  const xyz = [0,0,0], seen = new Set();
  if (text!=='()') for (const field of text.slice(1,-1).split(',')) {
    const m = /^([XYZ])=(-?\d+(?:\.\d+)?)$/.exec(field);
    if (!m || seen.has(m[1]) || !Number.isFinite(+m[2])) throw Error('Invalid component');
    seen.add(m[1]);
    xyz['XYZ'.indexOf(m[1])] = +m[2];
  }
  return xyz;
}

function explicit(text) {
  const [x,y,z] = components(text);
  return '(X='+x+',Y='+y+',Z='+z+')';
}

function readControl(dir,name) {
  const src = controls[name], file = join(dir,'Maps',name+'.unr');
  pinned(file,src.map);
  const pkg = openPackage(file), e = pkg.exports[src.ref-1];
  if (pkg.version!==src.version || pkg.license!==src.license ||
      pkg.objectName(src.ref)!==src.model || pkg.objectName(e.classRef)!=='Engine.Model')
    throw Error('Control model mismatch');
  const t = pinned(join(dir,name,'myLevel.t3d'),src.level);
  const actors = parseLevel(t.toString('latin1')).filter(a=>a.type==='Brush');
  const brushes = new Map();
  for (const a of actors) {
    const ref = pkg.exports.findIndex((e,i)=>pkg.objectName(i+1)===a.name)+1;
    if (!ref || pkg.resolve(ref).className!=='Engine.Brush') throw Error('Missing '+a.name);
    brushes.set(ref,a);
  }
  const data = pkg.data.subarray(e.dataOffset,e.dataOffset+e.size), c = {offset:42};
  if (readIndex(data,c)!==src.vectors) throw Error('Vector count');
  c.offset+=src.vectors*12;
  if (readIndex(data,c)!==src.points) throw Error('Point count');
  const points = Array.from({length:src.points},()=>{
    const p = [0,4,8].map(i=>data.readFloatLE(c.offset+i));
    c.offset+=12;
    if (!p.every(Number.isFinite)) throw Error('Invalid point');
    return p;
  });
  const tree = readModelTables(data,points,name+'.'+src.model,(ref,face,material)=>{
    const poly = brushes.get(ref)?.polygons[face];
    return !!poly && (poly.attrs.Texture??'')===pkg.objectName(material);
  });
  if (tree.maxPlaneErrorUE!==0 || tree.surfaces.some(s=>
    s.word!==Number(brushes.get(s.ref).polygons[s.face].attrs.Flags??0))) throw Error('Surface mismatch');
  return {tree,brushes};
}

function query(nodes,p) {
  const {zone,leaf} = locate(nodes,p,true), other = locate(nodes,p,false);
  if (zone!==other.zone || leaf!==other.leaf || !(zone===0 && leaf===-1 || zone>0 && leaf>=0))
    throw Error('Ambiguous control point');
  return {zone,leaf};
}

// Every finite box boundary, the first brush and all partition planes split
// the domain. One point suffices for each open rectangular cell.
export function cells(nodes,boxes,first,onCell) {
  const cuts = [0,1,2].map(k=>new Set([...boxes,first].flatMap(b=>b.axes[k])));
  for (const {p} of nodes) {
    const axis = p.findIndex((x,i)=>i<3 && Math.abs(x)===1);
    if (axis<0 || p.slice(0,3).some((x,k)=>k!==axis && x!==0)) throw Error('Non axial partition');
    cuts[axis].add(p[3]/p[axis]);
  }
  const [xs,ys,zs] = cuts.map(set=>{
    const a = [...set].sort((a,b)=>a-b);
    return [a[0]-1,...a.slice(1).map((x,i)=>(x+a[i])/2),a.at(-1)+1];
  });
  const errors = {full:0,empty:0,firstSubtract:0,ignoreSubtract:0};
  let open = 0;
  for (const x of xs) for (const y of ys) for (const z of zs) {
    const p = [x,y,z], observed = query(nodes,p).zone>0;
    const inside = boxes.some(b=>contains(b.axes,p));
    onCell?.(p,inside);
    open+=Number(observed);
    errors.full+=Number(observed!==inside);
    errors.empty+=Number(!observed);
    errors.firstSubtract+=Number(observed!==(inside || contains(first.axes,p)));
    errors.ignoreSubtract+=Number(observed);
  }
  return {count:xs.length*ys.length*zs.length,open,errors};
}

function verifyWalls(tree,boxes) {
  const omitted = [], walls = new Set();
  for (const {ref,axes,sides} of boxes) for (const [face,{axis,value,sign}] of sides.entries()) {
    const corners = axes.reduce((ps,a,k)=>ps.flatMap(p=>
      (k===axis?[value]:a).map(v=>[...p,v])),[[]]);
    const shared = boxes.some(b=>b.ref!==ref && b.sides.some(s=>
      s.axis===axis && s.value===value && s.sign===-sign) &&
      axes.every((a,i)=>i===axis || a.join()===b.axes[i].join()));
    const ids = tree.polygons.flatMap((p,i)=>p.ref===ref && p.face===face?[i]:[]);
    if (shared && !ids.length) {
      omitted.push({ref,face,axis,value});
      continue;
    }
    if (shared || ids.length!==1) throw Error('Unexpected control wall');
    const i = ids[0], poly = tree.polygons[i], {p} = tree.nodes[i];
    const actual = new Set(poly.ids.map(id=>tree.positions[id].join()));
    if (p[axis]!==sign || p[3]!==sign*value || actual.size!==4 ||
        corners.some(v=>!actual.has(v.join()))) throw Error('Wrong wall geometry');
    walls.add(i);
  }
  return {walls:walls.size,omitted};
}

function sheetProbe(tree,ref) {
  const id = tree.polygons.findIndex(p=>p.ref===ref);
  if (id<0) throw Error('Expected sheet');
  const {ids} = tree.polygons[id], {p,byte,pair} = tree.nodes[id];
  const center = [0,1,2].map(k=>ids.reduce((s,i)=>s+tree.positions[i][k],0)/ids.length);
  const sides = [-1,1].map(sign=>query(tree.nodes,center.map((x,k)=>x+sign*p[k])));
  return {ref,byte,pair,sides,word:tree.surfaces[tree.nodes[id].surface].word};
}

// Conservative support bounds. Propagate the entire convex hull on both
// sides of a straddled plane. May include extra leaves, never drops a tie.
export function possibleLeaves(nodes,points,radius) {
  if (!(radius>=0 && Number.isFinite(radius)) || !points.length ||
      points.some(p=>p.length!==3 || !p.every(Number.isFinite))) throw Error('Invalid hull');
  const leaves = [], pending = [0];
  while (pending.length) {
    const {p,links,pair,leaves:ids} = nodes[pending.pop()];
    const d = points.map(q=>q.reduce((s,x,k)=>s+p[k]*x,-p[3]));
    const reach = radius*Math.hypot(p[0],p[1],p[2]);
    for (const side of [0,1]) if (d.some(x=>(2*side-1)*x>=-reach)) {
      if (links[side]===-1) leaves.push({zone:pair[side],leaf:ids[side]});
      else pending.push(links[side]);
    }
  }
  return leaves;
}

export function inspectRegion() {
  const {actors,brushes,tree} = checkedLevel();
  const list = actors.filter(a=>a.type==='Brush'), first = list[0], b = brushes[0];
  const {location,prePivot,mainScale,postScale,rotation,rawCsg} = b.sourceProperties;
  if (first.name!=='Brush357' || b.ref!==7404 || rawCsg!==null || first.fields.CsgOper!==undefined ||
      rotation || [mainScale,postScale].some(s=>s.shearRate || s.scale.some(x=>x!==1)) ||
      b.polygons.length!==1 || tree.surfaces.some(s=>s.ref===b.ref)) throw Error('Unexpected first brush');
  const vs = b.polygons[0].vertices.map(p=>p.map((x,k)=>x+location[k]-prePivot[k]));
  const leaves = possibleLeaves(tree.nodes,vs,1);
  const i = list.findIndex(a=>a.name==='Brush281'), a = list[i];
  if (a.fields.CsgOper!=='CSG_Add' || a.fields.PolyFlags!=='8' ||
      a.polygons.length!==1 || a.polygons[0].attrs.Item!=='Sheet') throw Error('Unexpected sheet');
  return {first:first.name,firstModel:first.fields.Brush,leaves,sheet:sheetProbe(tree,brushes[i].ref)};
}

export function inspectControl(dir,name,checkTree) {
  const {tree,brushes} = readControl(dir,name);
  const [[ref,first],...rest] = brushes;
  if (first.fields.CsgOper!==undefined || tree.surfaces.some(s=>s.ref===ref))
    throw Error('Unexpected first brush');
  const asBox = ([id,a])=>box({...a,fields:{...a.fields,
    CsgOper:id===ref?'CSG_Subtract':a.fields.CsgOper,
    Location:explicit(a.fields.Location),PrePivot:explicit(a.fields.PrePivot)}},id);
  const boxes = rest.filter(([,a])=>a.fields.CsgOper==='CSG_Subtract').map(asBox);
  const grid = cells(tree.nodes,boxes,asBox([ref,first]),checkTree?.(tree));
  const geometry = verifyWalls(tree,boxes);
  const sheets = rest.filter(([,a])=>a.fields.CsgOper==='CSG_Add').map(([id,a])=>{
    if (a.polygons.length!==1 || a.polygons[0].attrs.Item!=='Sheet' || a.fields.PolyFlags!=='8')
      throw Error('Unexpected additive brush');
    return sheetProbe(tree,id);
  });
  if (geometry.walls+sheets.length!==tree.nodes.length || grid.errors.full ||
      sheets.some(s=>s.sides.some(side=>side.zone<=0))) throw Error('Unexplained control');
  return {name,first:first.name,firstModel:first.fields.Brush,boxes:boxes.length,grid,...geometry,sheets};
}
