import {clientFile} from "../../../scripts/client-sources.mjs";
// Offline reference only. Does not read a CSG result or install a runtime asset.
import {createHash} from 'node:crypto';
import {mkdirSync,readFileSync,writeFileSync} from 'node:fs';
import {join} from 'node:path';
import {pathToFileURL} from 'node:url';
import {openPackage} from './unreal-package.mjs';
import {edgeTable,readIndex,readModelTables} from './bsp-model400.mjs';
import {inspectZones,table} from './bsp-zone-audit.mjs';
import {auditFan,origin,triangulate} from './bsp-direct-geometry.mjs';

const sources = new Map([
  ['17_22',{model:'Model400',ref:1133,size:2663180,license:37,vectorCount:285,pointCount:4398,
    offset:56242,hash:'c6fb3504f369d07035e456f132d0e4c3923017824d771011d98cdc3bfbbad4b5'}],
  ['17_23',{model:'Model5',ref:1681,size:1351518,license:23,vectorCount:61,pointCount:93,
    offset:1893,hash:'04523530e178b8300a0c7c07b3d4d484611892588e11379c5b29d0ebb17a4462'}],
]);
const sha = b => createHash('sha256').update(b).digest('hex');

export function readSource(region,onTables) {
  const source = sources.get(region);
  if (!source) throw Error('Unsupported direct BSP region');
  const file = clientFile("Maps/"+region+".unr");
  if (sha(readFileSync(file))!==source.hash) throw Error('Unexpected package '+region);
  const pkg = openPackage(file);
  const {model,ref,size,license,vectorCount,pointCount,offset} = source;
  const e = pkg.exports[ref-1];
  if (pkg.version!==123 || pkg.license!==license || e?.size!==size ||
      pkg.objectName(ref)!==model || pkg.objectName(e.classRef)!=='Engine.Model')
    throw Error('Unexpected model '+region);
  const data = pkg.data.subarray(e.dataOffset,e.dataOffset+size);
  const c = {offset:42};
  function triples(count) {
    if (readIndex(data,c)!==count) throw Error('Unexpected triple count');
    return Array.from({length:count},()=>{
      const v = [0,4,8].map(k=>data.readFloatLE(c.offset+k));
      if (!v.every(Number.isFinite)) throw Error('Nonfinite model vector');
      c.offset+=12;
      return v;
    });
  }
  const vectors = triples(vectorCount), positions = triples(pointCount);
  if (c.offset!==offset) throw Error('Unexpected node offset');
  const tree = readModelTables(data,positions,model,(r,f,m)=>
    r>0 && pkg.resolve(r)?.className==='Engine.Brush' && f>=0 && (m===0 || !!pkg.objectName(m)));
  edgeTable(tree.polygons);
  onTables?.(model,tree,pkg);
  const zones = table(data,pkg,model);
  const {portals} = inspectZones(tree.nodes,tree.surfaces,zones);
  const skyZone = zones.findIndex(r=>r.name==='SkyZoneInfo0');
  if (skyZone<=0) throw Error('Missing sky zone');
  const surfaces = tree.surfaces.map(s=>({...s,brush:pkg.objectName(s.ref),
    materialName:s.material===0 ? null : pkg.objectName(s.material)}));
  return {region,model,ref,sha256:source.hash,origin,vectors,positions,surfaces,zones,skyZone,
    portals:portals.map(p=>p.id),nodes:tree.nodes.map((n,id)=>({...n,id,ids:tree.polygons[id].ids}))};
}

// BSM1, one batch per signed package material reference, as in src/bsp/mesh_wire.rs.
function encode(batches) {
  const rows = [...batches].sort(([a],[b])=>a-b);
  const size = rows.reduce((n,[,b])=>n+12+32*b.positions.length+4*b.indices.length,8);
  const out = Buffer.alloc(size);
  out.write('BSM1');
  let off = out.writeUInt32LE(rows.length,4);
  for (const [id,b] of rows) {
    off = out.writeInt32LE(id,off);
    off = out.writeUInt32LE(b.positions.length,off);
    off = out.writeUInt32LE(b.indices.length,off);
    for (const values of [b.positions,b.normals,b.uv]) {
      for (const v of values) for (const x of v) {
        if (!Number.isFinite(Math.fround(x))) throw Error('Invalid mesh attribute');
        off = out.writeFloatLE(x,off);
      }
    }
    for (const i of b.indices) off = out.writeUInt32LE(i,off);
  }
  if (off!==size) throw Error('Mesh size mismatch');
  return out;
}

export function extract(region,onDraw,onTables) {
  const source = readSource(region,onTables);
  const {positions,vectors,surfaces,nodes,skyZone} = source;
  const groups = {sky:new Map(),other:new Map()};
  const rejected = [];
  const fan = {affected:0,zero:0,reversed:0};
  for (const node of nodes) {
    const s = surfaces[node.surface], points = node.ids.map(i=>positions[i]);
    node.group = node.pair.includes(skyZone) ? 'sky' : 'other';
    const n = node.p.slice(0,3);
    const {zero,reversed} = auditFan(points,n);
    if (zero || reversed) fan.affected++;
    fan.zero+=zero;
    fan.reversed+=reversed;
    const {render,indices,sourceIssue,renderIssue} = triangulate(points,n);
    if (!indices) {
      node.draw = null;
      rejected.push({id:node.id,ref:s.ref,face:s.face,sourceIssue,renderIssue});
      continue;
    }
    const batches = groups[node.group];
    if (!batches.has(s.material)) batches.set(s.material,{positions:[],normals:[],uv:[],indices:[]});
    const b = batches.get(s.material);
    const firstVertex = b.positions.length;
    node.draw = {firstVertex,firstIndex:b.indices.length,indexCount:indices.length};
    b.positions.push(...render);
    b.indices.push(...indices.map(i=>firstVertex+i));
    onDraw?.(node.id,indices);
    // Source units, before any texture size, material transform or panning.
    const base = positions[s.base], axes = s.vectors.slice(1).map(i=>vectors[i]);
    for (const point of points) {
      b.normals.push([n[0],n[2],n[1]]);
      b.uv.push(axes.map(v=>v.reduce((sum,x,i)=>sum+x*(point[i]-base[i]),0)));
    }
  }
  const files = {}, meshes = {};
  for (const [group,batches] of Object.entries(groups)) {
    const bytes = encode(batches);
    const file = region+'-'+group+'.bsm1';
    files[file] = bytes;
    meshes[group] = {file,sha256:sha(bytes),materials:batches.size,
      nodes:nodes.filter(n=>n.group===group && n.draw).length,
      triangles:[...batches.values()].reduce((sum,b)=>sum+b.indices.length/3,0)};
  }
  return {files,report:{...source,meshes,fan,rejected}};
}

if (process.argv[1] && import.meta.url===pathToFileURL(process.argv[1]).href) {
  const [out,...extra] = process.argv.slice(2);
  if (!out || extra.length) throw Error('Expected one new private output directory');
  const results = [...sources.keys()].map(region=>extract(region));
  mkdirSync(out);
  const hex = (_,v)=>typeof v==='bigint' ? '0x'+v.toString(16) : v;
  for (const {files,report} of results) {
    for (const [file,bytes] of Object.entries(files)) writeFileSync(join(out,file),bytes,{flag:'wx'});
    writeFileSync(join(out,report.region+'.json'),JSON.stringify(report,hex)+'\n',{flag:'wx'});
    console.log(report.region,report.meshes,'rejected',report.rejected.length);
  }
}
