// Read-only check of the Level T3D dialect emitted by UCC 2107 for 17_22.
import {readFileSync} from 'node:fs';
import {createHash} from 'node:crypto';
import {join} from 'node:path';
import {pathToFileURL} from 'node:url';
import {audit} from './bsp-coordinate-audit.mjs';
import {openPackage} from './unreal-package.mjs';
import {readBrushTags} from './bsp-tags.mjs';
import {scanPackage} from '../materials/package-tables.mjs';
import {readByteEnumBinding, readEnumEvidence} from '../materials/class-evidence.mjs';

export function operations(file) {
  let values;
  scanPackage(readFileSync(file), 'Engine.u', {textureMetadata:false, onPackage({data,names,exports}) {
    const raw = e => data.subarray(e.offset, e.offset + e.size);
    const props = exports.filter(e => e.path === 'Engine.Brush.CsgOper' && e.classPath === 'Core.ByteProperty');
    if (props.length !== 1) throw Error('Expected one Brush.CsgOper');
    const binding = readByteEnumBinding(raw(props[0]), names, exports);
    if (binding.enumPath !== 'Engine.Brush.ECsgOper') throw Error('Unexpected CsgOper binding');
    values = readEnumEvidence(raw(exports[binding.enumRef-1]), names, exports).values;
  }});
  return values;
}

function triple(s) {
  const parts = s.split(',');
  if (parts.length !== 3 || parts.some(p => !/^[+-]?\d+\.\d{6}$/.test(p) || !Number.isFinite(+p)))
    throw Error('Invalid T3D vector: ' + s);
  return parts.map(Number);
}

export function parseLevel(text) {
  const lines = text.trim().split(/\r?\n/).map(s => s.trim());
  if (lines.shift() !== 'Begin Map' || lines.pop() !== 'End Map') throw Error('Incomplete map');
  const actors = [], names = new Set();
  let actor, poly;
  for (const line of lines) {
    if (line.startsWith('Begin Actor ')) {
      if (actor) throw Error('Nested actor');
      const match = /^Begin Actor Class=(\S+) Name=(\S+)$/.exec(line);
      if (!match || names.has(match[2])) throw Error('Invalid or duplicate actor: ' + line);
      names.add(match[2]);
      actor = {type:match[1], name:match[2], fields:{}, polygons:[]};
      actors.push(actor);
    } else if (line === 'End Actor') {
      if (!actor || poly) throw Error('Unexpected actor boundary');
      actor = null;
    } else if (actor?.type === 'Brush') {
      if (line === 'Begin Polygon' || line.startsWith('Begin Polygon ')) {
        if (poly) throw Error('Nested polygon');
        const attrs = Object.fromEntries([...line.matchAll(/\b(\w+)=(\S+)/g)].map(m => [m[1],m[2]]));
        poly = {attrs, vertices:[]};
      } else if (line === 'End Polygon') {
        if (!poly || poly.vertices.length < 3) throw Error('Invalid polygon');
        actor.polygons.push(poly);
        poly = null;
      } else if (poly) {
        const m = /^(Vertex|Origin|Normal|TextureU|TextureV)\s+(.+)$/.exec(line);
        if (!m || m[1] in poly) throw Error('Unexpected polygon field: ' + line);
        if (m[1] === 'Vertex') poly.vertices.push(triple(m[2]));
        else poly[m[1]] = triple(m[2]);
      } else {
        const m = /^(\w+)=(.*)$/.exec(line);
        if (m) {
          if (Object.hasOwn(actor.fields,m[1])) throw Error('Duplicate field ' + m[1]);
          actor.fields[m[1]] = m[2];
        }
      }
    }
  }
  if (actor || !actors.length) throw Error('Incomplete actors');
  return actors;
}

export function compare(actors, brushes, ops, objectName, liveRefs, brushFlags) {
  const list = actors.filter(a => a.type === 'Brush');
  if (!brushes.length || list.length !== brushes.length) throw Error('Brush count mismatch');
  const sheets = new Map(), missingCsg = [], differences = {}, examples = [];
  let polygons = 0, vertices = 0, omittedZeroFlags = 0, omittedZeroAxes = 0;
  const counts = {};
  for (const a of actors) counts[a.type] = (counts[a.type] ?? 0) + 1;
  for (const [i,b] of brushes.entries()) {
    const a = list[i], f = a.fields;
    if (a.name !== b.name || a.polygons.length !== b.polygons.length || !a.polygons.length)
      throw Error('Order or polygon count mismatch at ' + b.name);
    function check(ok, field, face) {
      if (ok) return;
      differences[field] = (differences[field] ?? 0) + 1;
      if (examples.length < 10) examples.push({ref:b.ref,face,field});
    }
    function vector(actual, expected, field, face) {
      check(actual?.length === 3 && actual.every((v,k) => Math.abs(v-expected[k]) <= 0.000000501), field, face);
    }
    for (const [field,key] of [['Location','location'],['PrePivot','prePivot']]) {
      const expected = b.sourceProperties[key];
      if (!/^\([XYZ]=[+-]?\d+\.\d{6}(,[XYZ]=[+-]?\d+\.\d{6})*\)$/.test(f[field]))
        throw Error('Invalid ' + field);
      const parts = f[field].slice(1,-1).split(',').map(s => s.split('='));
      const axes = new Map(parts);
      if (axes.size !== parts.length) throw Error('Duplicate axis');
      for (const [k,axis] of [...'XYZ'].entries()) {
        if (axes.has(axis)) check(Math.abs(Number(axes.get(axis))-expected[k]) <= 0.000000501,field);
        else if (expected[k] === 0) omittedZeroAxes++;
        else check(false,field);
      }
    }
    check(f.Brush === "Model'17_22." + objectName(b.modelRef) + "'", 'model');
    check(!f.Rotation && b.sourceProperties.rotation === null, 'rotationTag');
    check(f.PolyFlags === brushFlags(b.ref), 'PolyFlags');
    for (const [field,key] of [['MainScale','mainScale'],['PostScale','postScale']]) {
      const s = b.sourceProperties[key];
      check(f[field] === '(SheerAxis=SHEER_ZX)' && s.shearAxis === 5 &&
        s.shearRate === 0 && s.scale.every(v => v === 1),field);
    }
    if (b.csgOper === null) missingCsg.push({ref:b.ref,name:b.name,live:liveRefs.has(b.ref)});
    check(b.csgOper === null ? f.CsgOper === undefined : !!f.CsgOper && f.CsgOper === ops[b.csgOper], 'CsgOper');
    for (const [j,p] of b.polygons.entries()) {
      const t = a.polygons[j], {Texture,Flags,Item} = t.attrs;
      polygons++;
      if (Flags === undefined && p.flags === 0) omittedZeroFlags++;
      else check(Flags === String(p.flags), 'flags',j);
      check(Texture === objectName(p.materialRef),'material',j);
      for (const [field,key] of [['Origin','base'],['Normal','normal'],['TextureU','textureU'],['TextureV','textureV']])
        vector(t[field],p[key],field,j);
      check(t.vertices.length === p.vertices.length,'vertexCount',j);
      p.vertices.forEach((v,k) => vector(t.vertices[k],v,'vertex',j));
      vertices += p.vertices.length;
      if (b.polygons.length === 1) {
        const key = [Item,Flags,Texture,f.PolyFlags].join('|');
        const group = sheets.get(key) ?? {item:Item,flags:p.flags.toString(16).padStart(8,'0'),
          texture:Texture,brushFlags:f.PolyFlags ?? null,count:0,live:0};
        group.count++;
        if (liveRefs.has(b.ref)) group.live++;
        sheets.set(key,group);
      }
    }
  }
  return {counts,polygons,vertices,omittedZeroFlags,omittedZeroAxes,missingCsg,sheets:[...sheets.values()],differences,examples};
}

// Hypothesis for this package only. Counts include every stored surface, once.
export function compareWords(surfaces, brushes, brushFlags) {
  const source = new Map(brushes.map(b => [b.ref,b]));
  const changes = {}, mismatches = [];
  for (const {ref,face,word} of surfaces) {
    const flags = source.get(ref).polygons[face].flags >>> 0;
    const combined = (flags | Number(brushFlags(ref) ?? 0)) >>> 0;
    if (combined !== word) mismatches.push({ref,face,combined,word});
    if (word !== flags) {
      const key = flags.toString(16) + ' -> ' + word.toString(16);
      changes[key] = (changes[key] ?? 0) + 1;
    }
  }
  return {total:surfaces.length,changes,mismatches};
}

export function auditLevel(map,bundle,t3d,engine,editor,onTree) {
  const ops = operations(engine);
  if (JSON.stringify(ops) !== JSON.stringify(operations(editor))) throw Error('Different CSG enums');
  const surfaces = [];
  const {connectivity} = audit(map,bundle,s => surfaces.push(s),onTree);
  const pkg = openPackage(map);
  const {brushes} = JSON.parse(readFileSync(join(bundle,'editable.json')));
  const bytes = readFileSync(t3d);
  const brushFlags = ref => {
    const tags = readBrushTags(pkg,pkg.exports[ref-1]).tags.filter(t => t.name === 'PolyFlags');
    if (!tags.length) return undefined;
    if (tags.length !== 1 || tags[0].type !== 2 || tags[0].rawHex.length !== 8) throw Error('Invalid PolyFlags');
    return String(Buffer.from(tags[0].rawHex,'hex').readInt32LE());
  };
  const actors = parseLevel(bytes.toString('latin1'));
  const result = compare(actors,brushes,ops,pkg.objectName,
    new Set(connectivity.liveBrushRefs),brushFlags);
  const words = compareWords(surfaces,brushes,brushFlags);
  return {actors,brushes,report:{sha256:createHash('sha256').update(bytes).digest('hex'),ops,...result,words}};
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  const [map,bundle,t3d,engine,editor,...extra] = process.argv.slice(2);
  if (!editor || extra.length) throw Error('Expected map bundle level.t3d client/Engine.u editor/Engine.u');
  const {report} = auditLevel(map,bundle,t3d,engine,editor);
  console.log(JSON.stringify(report,null,2));
  if (Object.keys(report.differences).length || report.words.mismatches.length) process.exitCode = 1;
}
