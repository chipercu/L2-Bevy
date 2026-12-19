import {contactSupport} from './bsp-contact-support.mjs';

// Diagnostic layouts observed in pinned region and control packages.
// Retain the native index space. No welding or conversion to production BSP.
export function readIndex(data, cursor) {
  const byte = () => {
    if (cursor.offset >= data.length) throw Error('Truncated compact index');
    return data[cursor.offset++];
  };
  const first = byte();
  let value = first & 63;
  for (let shift = 6, more = first & 64; more; shift += 7) {
    const b = byte();
    if (shift === 27 && b > 15) throw Error('Compact index overflow');
    value += (b & 127) * 2 ** shift;
    more = b & 128;
  }
  return first & 128 ? -value : value;
}

export function validateTree(nodes) {
  const pending = [0];
  const seen = new Set();
  while (pending.length) {
    const id = pending.pop();
    if (!nodes[id] || seen.has(id)) throw Error('Invalid node link');
    seen.add(id);
    for (const child of nodes[id].links) if (child !== -1) pending.push(child);
  }
  if (seen.size !== nodes.length) throw Error('Unreachable node');
}

export function edgeTable(polygons) {
  const edges = new Map();
  for (const {ids, ref, face} of polygons) {
    if (ids.length < 3 || new Set(ids).size !== ids.length) throw Error('Invalid polygon loop');
    for (let i = 0; i < ids.length; i++) {
      const a = ids[i], b = ids[(i+1) % ids.length];
      const key = Math.min(a,b) + '/' + Math.max(a,b);
      if (!edges.has(key)) edges.set(key, []);
      edges.get(key).push({a, b, ref, face});
    }
  }
  return edges;
}

// Include partial and longer edges even when endpoint indices differ.
export function overlappingX(edges, positions, [left,y,z], right) {
  if (!(left < right)) throw Error('Empty interval');
  return [...edges.values()].flat().filter(({a,b}) => {
    const [x0,y0,z0] = positions[a], [x1,y1,z1] = positions[b];
    return y0 === y && y1 === y && z0 === z && z1 === z &&
      Math.max(left, Math.min(x0,x1)) < Math.min(right, Math.max(x0,x1));
  });
}

export function nearestSourceCorner(brush, face, point) {
  const {location, prePivot} = brush.sourceProperties;
  return brush.polygons[face].vertices.map((vertex, corner) => {
    const world = vertex.map((x,i) => x + (location[i] - prePivot[i]));
    const deltaUE = world.map((x,i) => point[i] - x);
    return {corner, deltaUE, distanceUE: Math.hypot(...deltaUE),
      roundedMatch: world.every((x,i) => Math.fround(x) === point[i])};
  }).reduce((a,b) => a.distanceUE <= b.distanceUE ? a : b);
}

// Raw observations only. Do not assign collision behavior to the two candidate bits.
export function nodeEvidence(nodes, surfaces, sheets) {
  const groups = new Map(), contacts = new Map();
  for (const {surface,byte,pair} of nodes) {
    const {ref,face,material,word} = surfaces[surface];
    const sheet = sheets.has(ref);
    const key = [sheet ? material : 'volume',word,byte].join('/');
    const group = groups.get(key) ?? {sheetMaterial:sheet ? material : null,
      word:word.toString(16),byte,count:0,unequal:0};
    group.count++;
    if (pair[0] !== pair[1]) group.unequal++;
    groups.set(key,group);
    if ([151,299,272,309,237,338].includes(ref)) {
      const id = [ref,face,word,byte,...pair].join('/');
      const row = contacts.get(id) ?? {ref,face,word:word.toString(16),byte,pair,count:0};
      row.count++;
      contacts.set(id,row);
    }
  }
  return {groups:[...groups.values()],contacts:[...contacts.values()]};
}

// Callers verify the package identity before using these offsets.
// Observed layout of Model400 in this specific package only. The two positive
// compact counts delimit consecutive arrays of f32 triples. No node decoding.
export function coordinateTables(pkg) {
  const model = pkg.exports[1133 - 1];
  if (pkg.objectName(1133) !== 'Model400' || model.size !== 2663180 ||
      pkg.objectName(model.classRef).split('.').pop() !== 'Model') {
    throw Error('Unexpected Model400');
  }
  const data = pkg.data.subarray(model.dataOffset, model.dataOffset + model.size);
  let offset = 42;
  function count() {
    const first = data[offset++];
    const second = data[offset++];
    if ((first & 192) !== 64 || second >= 128) throw Error('Unexpected compact count');
    return (first & 63) + second * 64;
  }
  const vectors = count();
  const vectorStart = offset;
  offset += 12 * vectors;
  const points = count();
  if (vectors !== 285 || points !== 4398 || offset + points * 12 !== 56242) {
    throw Error('Unexpected coordinate block');
  }
  function triples(length, start) {
    return Array.from({length}, (_, n) => {
      const triple = [0, 4, 8].map(i => data.readFloatLE(start + 12*n + i));
      if (!triple.every(Number.isFinite)) throw Error('Invalid model coordinate');
      return triple;
    });
  }
  return {data, positions: triples(points, offset), vectors: triples(vectors, vectorStart)};
}

export function readModelTables(data, positions, model, matchesSurface, onSurface) {
  const layout = {
    Model400: {nodes:[56242,2666], surfaces:[299313,1067], pool:[339847,58490], end:527067, vectors:285},
    Model5: {nodes:[1893,61], surfaces:[7251,39], pool:[8631,1010], end:11288, vectors:61},
    'Entry.Model1': {nodes:[212,6], surfaces:[735,6], pool:[946,72], end:1092, vectors:6},
    'SkyLevel.Model29': {nodes:[560,11], surfaces:[1518,11], pool:[1904,104], end:2114, vectors:18},
  }[model];
  if (!layout?.nodes) throw Error('Unknown diagnostic model');
  const cursor = {offset: layout.nodes[0]};
  const index = () => readIndex(data, cursor);
  function expect(offset, count) {
    if (cursor.offset !== offset || index() !== count) throw Error('Unexpected array at ' + offset);
  }
  function plane() {
    const p = [0,4,8,12].map(i => data.readFloatLE(cursor.offset + i));
    cursor.offset += 16;
    if (!p.every(Number.isFinite) || Math.abs(Math.hypot(...p.slice(0,3)) - 1) > 1e-5) {
      throw Error('Invalid plane');
    }
    return p;
  }
  expect(...layout.nodes);
  const ranges = [], planeOffsets = [];
  const nodes = Array.from({length: layout.nodes[1]}, () => {
    const p = plane();
    const mask = data.readBigUInt64LE(cursor.offset);
    const byte = data.readUInt8(cursor.offset + 8);
    cursor.offset += 9;
    const first = index(), surface = index(), links = [index(), index(), index()];
    planeOffsets.push(index());
    index();
    const pair = [data.readUInt8(cursor.offset+32),data.readUInt8(cursor.offset+33)];
    cursor.offset += 34;
    const size = data.readUInt8(cursor.offset++);
    const leaves = [data.readInt32LE(cursor.offset),data.readInt32LE(cursor.offset+4)];
    ranges.push({section:data.readInt32LE(cursor.offset+8),start:data.readInt32LE(cursor.offset+12)});
    cursor.offset += 20;
    return {p, first, surface, links, size, byte, pair, mask, leaves};
  });
  validateTree(nodes);
  expect(...layout.surfaces);
  const surfaces = Array.from({length: layout.surfaces[1]}, () => {
    const material = index();
    const word = data.readUInt32LE(cursor.offset);
    cursor.offset += 4;
    const base = index(), vectors = [index(), index(), index()];
    const face = index(), ref = index(), p = plane();
    cursor.offset += 8;
    if (!positions[base] || vectors.some(i => i < 0 || i >= layout.vectors) ||
        !matchesSurface(ref,face,material)) throw Error('Invalid surface binding');
    onSurface?.({face,ref,word});
    return {face, ref, p, material, word, base, vectors};
  });
  expect(...layout.pool);
  // Only live ranges referenced by nodes represent polygon corners.
  const second = [];
  const pool = Array.from({length: layout.pool[1]}, () => {
    const id = index();
    second.push(index());
    return id;
  });
  if (cursor.offset !== layout.end) throw Error('Unexpected pool end');
  const slots = new Set();
  let maxPlaneErrorUE = 0;
  const polygons = nodes.map(({first, surface, p, size}) => {
    const s = surfaces[surface];
    if (!s || p.slice(0,3).reduce((sum,x,i) => sum + x*s.p[i], 0) < 0.99999) {
      throw Error('Inconsistent node surface');
    }
    const ids = Array.from({length: size}, (_, i) => {
      const slot = first+i, id = pool[slot], point = positions[id];
      if (!point || slots.has(slot)) throw Error('Invalid live vertex slot');
      slots.add(slot);
      const distance = Math.abs(point.reduce((sum,x,k) => sum+x*p[k], -p[3]));
      maxPlaneErrorUE = Math.max(maxPlaneErrorUE, distance);
      return id;
    });
    return {ids, face: s.face, ref: s.ref};
  });
  return {data,nodes,surfaces,polygons,positions,ranges,planeOffsets,pool,second,liveCorners:slots.size,maxPlaneErrorUE};
}

export function inspectModel(data, positions, brushes, onSurface, onTree) {
  const sources = new Map(brushes.map(b => [b.ref, b.polygons]));
  const {nodes,surfaces,polygons,pool,second,liveCorners,maxPlaneErrorUE} = readModelTables(data,positions,
    'Model400',(ref,face,material)=>sources.get(ref)?.[face]?.materialRef===material,onSurface);
  const edges = edgeTable(polygons);
  onTree?.({data,nodes,surfaces,polygons,positions,pool,second});
  const groups = [...edges.values()];
  const uses = id => polygons.filter(p => p.ids.includes(id)).map(p => [p.ref,p.face]);
  const references = [[1139,299,0],[1204,299,2],[4276,309,1],[4276,338,1]];
  const cornerComparisons = references.map(([id,ref,face]) => {
    if (!uses(id).some(([r,f]) => r === ref && f === face)) throw Error('Missing incidence');
    const brush = brushes.find(b => b.ref === ref);
    return {id, ref, face, ...nearestSourceCorner(brush, face, positions[id])};
  });
  return {
    nodes: nodes.length, surfaces: surfaces.length, liveCorners, maxPlaneErrorUE,
    liveBrushRefs: [...new Set(polygons.map(p => p.ref))].sort((a,b) => a-b),
    observations: nodeEvidence(nodes,surfaces,new Set(brushes.filter(b => b.polygons.length===1).map(b=>b.ref))),
    indexedEdges: edges.size,
    otherThanTwo: groups.filter(g => g.length !== 2).length,
    sameDirectionPairs: groups.filter(g => g.length === 2 && g[0].a === g[1].a).length,
    upper151_299: overlappingX(edges, positions, positions[1142], positions[1207][0]),
    overlap272_309: overlappingX(edges, positions,
      [-80695.0078125, 155341.984375, -3026], positions[4276][0]),
    lower151_299: [1139,1204].map(id => ({id, point: positions[id], owners: uses(id)})),
    right272_309: uses(4276),
    cornerComparisons,
    support: contactSupport(polygons,positions,brushes,[1139,1204,4276]),
  };
}
