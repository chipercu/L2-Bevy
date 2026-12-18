// Private V213 measurements. One projected union per (brush, source face).
import {writeFileSync} from 'node:fs';
import {pathToFileURL} from 'node:url';
import {extract} from './bsp-direct.mjs';
import {coverage} from './bsp-coverage.mjs';
import {replayAll} from './bsp-history.mjs';
import {indexReplay,measureOpposed} from './bsp-opposed.mjs';
import {inspectCoverage,sweepGrid} from './bsp-v212.mjs';

const key = p=>p.ref+'/'+p.face;
const union = masks=>masks.reduce((a,b)=>a|b,0n);
const intersection = masks=>masks.reduce((a,b)=>a&b);

// Projected native vertices are relative to the map origin in UE. The BCI1
// inputs are local metres. Convert them to UE on the integer grid, avoiding
// loss of low bits from multiplying and adding the world origin in f64.
export function projectedLayers(layers) {
  const coords = layers.map(l=>l.mesh).flat(3);
  if (!coords.every(Number.isFinite)) throw Error('Invalid projection coordinate');
  let scale = 1;
  while (!coords.every(x=>Number.isInteger(x*scale))) {
    scale*=2;
    if (!Number.isFinite(scale)) throw Error('Unsupported projection precision');
  }
  const grid = [], vertices = new Map(), triangles = new Map();
  function record(mesh,unit=1n) {
    return mesh.map(tri=>{
      if (tri.length!==3) throw Error('Expected triangle');
      const indices = tri.map(p=>{
        if (p.length!==2) throw Error('Expected projection');
        const v = p.map(x=>BigInt(x*scale)*unit), k = v.join();
        if (!vertices.has(k)) {
          vertices.set(k,grid.length);
          grid.push(v);
        }
        return vertices.get(k);
      }).sort((a,b)=>a-b);
      const k = indices.join();
      if (!triangles.has(k)) triangles.set(k,{indices,mask:0n});
      return triangles.get(k);
    });
  }
  const records = layers.map(l=>record(l.mesh,l.metres?100n:1n));
  const cells = sweepGrid(grid,[...triangles.values()],scale);
  if (cells.some(c=>!(c.area>0 && Number.isFinite(c.area)))) throw Error('Invalid sweep cell');
  const mask = list=>union(list.map(t=>t.mask));
  // Sum differences directly rather than subtracting two large, nearly equal
  // totals. The masks represent open cells; boundaries have zero area.
  const area = mask=>{
    let sum = 0, error = 0;
    for (const c of cells) if (mask&c.bit) {
      const term = c.area-error, next = sum+term;
      error = (next-sum)-term;
      sum = next;
    }
    return sum/10000;
  };
  return {masks:records.map(mask),area};
}

export function measureOwner(fixed,blocks,reference) {
  if (!blocks.length || blocks.some(b=>!b.options.length)) throw Error('Missing contour choices');
  if (reference!==null && !reference.length) throw Error('Missing reference');
  const {masks:[base,target,...alternatives],area} = projectedLayers([
    {mesh:fixed},{mesh:reference??[],metres:true},...blocks.flatMap(b=>b.options),
  ]);
  let offset = 0;
  const options = blocks.map(b=>b.options.map(()=>alternatives[offset++]));
  const compare = mask=>{
    const onlyModel = area(mask&~target), onlyV198 = area(target&~mask);
    return {common:area(mask&target),onlyModel,onlyV198,difference:onlyModel+onlyV198};
  };
  let choices = [{mask:base,ids:[]}];
  let rawVariable = 0n;
  for (const [i,masks] of options.entries()) {
    rawVariable |= union(masks)^intersection(masks);
    choices = choices.flatMap(c=>masks.map((m,j)=>({
      mask:c.mask|m,ids:[...c.ids,blocks[i].options[j].id],
    })));
  }
  const masks = choices.map(c=>c.mask);
  const always = intersection(masks), possible = union(masks), variable = possible^always;
  const counts = {combinations:choices.length,distinct:new Set(masks).size,
    fixedArea:area(base),always:area(always),possible:area(possible),variable:area(variable),
    maskedByFixed:area(rawVariable&base),maskedByOtherBlocks:area(rawVariable&~base&~variable)};
  if (reference===null) return counts;
  const variants = choices.map(({ids,mask})=>({ids,...compare(mask),
    variableError:area((mask^target)&variable)}));
  const sorted = variants.slice().sort((a,b)=>a.variableError-b.variableError);
  const select = field=>variants.find(v=>v.ids.every((id,i)=>id===blocks[i][field]));
  const fan = select('fan'), probes = select('probes');
  if (!fan || !probes) throw Error('Missing V212 class');
  const onlyModel = area(always&~target), onlyV198 = area(target&~possible);
  return {...counts,v198:area(target),omitted:compare(base),
    invariant:{onlyModel,onlyV198,difference:onlyModel+onlyV198},
    fan,probes,best:sorted[0],worst:sorted.at(-1),variants};
}

// Independent V206 floating-point sweep on the same axial projection.
// This threshold validates the integration, never the input geometry.
function crossCheck(fixed,blocks,reference,variants) {
  let maxError = 0;
  for (const variant of variants) {
    const disputed = blocks.flatMap((b,i)=>b.options.find(o=>o.id===variant.ids[i]).mesh);
    const model = fixed.concat(disputed).map(t=>t.map(p=>p.map(x=>x/100)));
    const other = coverage(model,reference);
    maxError = Math.max(maxError,Math.abs(other.onlyZ-variant.onlyModel),
      Math.abs(other.onlyV198-variant.onlyV198),Math.abs(other.common-variant.common));
  }
  if (!(maxError<=1e-8)) throw Error('Independent sweep disagrees');
  return maxError;
}

function ownerInput(report,draws,rows,mesh) {
  const {axis,u,v,sign,ref} = rows[0];
  const name = key(rows[0]);
  const nodes = report.nodes.filter(n=>key(report.surfaces[n.surface])===name);
  const fixed = [], blocks = [], depth = [];
  for (const n of nodes) {
    if (n.group!=='other' || n.p[axis]!==sign || n.p.slice(0,3).some((x,i)=>i!==axis && x!==0))
      throw Error('Inconsistent projection '+name);
    const points = n.ids.map(i=>{
      const p = report.positions[i];
      depth.push(p[axis]);
      return [p[u]-report.origin[u],sign*(p[v]-report.origin[v])];
    });
    const draw = draws.get(n.id);
    if (draw) {
      for (let i=0;i<draw.length;i+=3) fixed.push(draw.slice(i,i+3).map(k=>points[k]));
      continue;
    }
    const row = rows.find(r=>r.id===n.id);
    if (!row || row.pointIds.join()!==n.ids.join()) throw Error('Unbound contour '+n.id);
    const {classes,fan} = row.source.coverage.both;
    const options = classes.map(({id})=>({
      id,mesh:row.choices[id].map(t=>t.map(i=>points[i])),
    }));
    blocks.push({node:n.id,options,fan,probes:row.v198?.match??(classes.length===1?fan:null)});
  }
  if (blocks.length!==rows.length) throw Error('Incomplete owner '+name);
  const shell = ref===125;
  if (shell && mesh.length) throw Error('Unexpected shell reference');
  const reference = shell?null:mesh.map(t=>t.map(([x,y,z])=>{
    const p = [x,z,y];
    return [p[u],sign*p[v]];
  }));
  const result = measureOwner(fixed,blocks,reference);
  const sweepError = shell?null:crossCheck(fixed,blocks,reference,result.variants);
  return {key:name,shell,nodes:nodes.length,axis,depthUE:[Math.min(...depth),Math.max(...depth)],
    disputed:blocks.map(b=>b.node),fixedTriangles:fixed.length,
    modelTriangles:fixed.length+rows.reduce((s,r)=>s+r.pointIds.length-2,0),
    replayTriangles:mesh.length,sweepError,...result};
}

// V207 slab measurement for the largest V198-only remainder. The 369/4
// rejected loop has one two-sided footprint, so any V212 layout suffices.
function opposed369(report,draws,reference,row) {
  if (row.variable!==0 || row.key!=='369/4') throw Error('Expected invariant 369/4');
  const z = [], original = [];
  for (const n of report.nodes) {
    if (key(report.surfaces[n.surface])!==row.key) continue;
    const points = n.ids.map(i=>{
      const [x,y,z] = report.positions[i].map((v,j)=>(v-report.origin[j])/100);
      return [x,z,y];
    });
    const fan = points.slice(2).map((p,i)=>[points[0],points[i+1],p]);
    z.push(...fan);
    const indices = draws.get(n.id);
    if (!indices) original.push(...fan);
    else for (let i=0;i<indices.length;i+=3) original.push(indices.slice(i,i+3).map(j=>points[j]));
  }
  const index = indexReplay([...reference].map(([k,v])=>[k,{v}]));
  const v = reference.get(row.key);
  return measureOpposed(index,row.key,{z,v},original,row.invariant.onlyV198,report);
}

function summarize(rows) {
  const sum = f=>rows.reduce((s,r)=>s+f(r),0);
  const modes = ['omitted','fan','probes','best','worst'];
  const totals = {owners:rows.length,nodes:sum(r=>r.nodes),model:sum(r=>r.modelTriangles),
    v198:sum(r=>r.replayTriangles),variable:sum(r=>r.variable),
    masked:sum(r=>r.maskedByFixed+r.maskedByOtherBlocks)};
  for (const mode of [...modes,'invariant']) {
    const fields = ['onlyModel','onlyV198','difference'];
    if (mode!=='invariant') fields.push('common');
    totals[mode] = Object.fromEntries(fields.map(k=>[k,sum(r=>r[mode][k])]));
  }
  return totals;
}

export function inspectOwners(preview) {
  const audit = inspectCoverage(preview);
  const draws = new Map();
  const {report} = extract('17_22',(id,indices)=>draws.set(id,indices));
  const keys = [...new Set(audit.rows.map(key))];
  const reference = replayAll(preview);
  const owners = keys.map(k=>ownerInput(report,draws,audit.rows.filter(r=>key(r)===k),reference.get(k)??[]));
  const matched = owners.filter(r=>!r.shell);
  const opposed = opposed369(report,draws,reference,matched.find(r=>r.key==='369/4'));
  return {level:audit.level,unit:'m2',totals:summarize(matched),matched,shell:owners.filter(r=>r.shell),opposed};
}

if (process.argv[1] && import.meta.url===pathToFileURL(process.argv[1]).href) {
  const [file,preview,...extra] = process.argv.slice(2);
  if (!file || !preview || extra.length) throw Error('Expected new JSON path and V198 preview directory');
  const r = inspectOwners(preview);
  writeFileSync(file,JSON.stringify(r,null,2),{flag:'wx'});
  console.log(r.totals);
}
