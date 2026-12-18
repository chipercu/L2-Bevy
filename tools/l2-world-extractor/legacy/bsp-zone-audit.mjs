// Diagnostic only. Pinned zone tables, with V201 actor checks restricted to 17_22.
import {readFileSync} from 'node:fs';
import {createHash} from 'node:crypto';
import {pathToFileURL} from 'node:url';
import {audit} from './bsp-coordinate-audit.mjs';
import {readIndex,validateTree} from './bsp-model400.mjs';
import {openPackage} from './unreal-package.mjs';

const bit = n => 1n << BigInt(n);

export function table(data,pkg,model='Model400') {
  if (model!=='Model400' && model!=='Model5') throw Error('Unknown zone layout');
  const [start,count,end] = model==='Model400' ? [527075,17,527442] : [11296,3,11359];
  const c = {offset:start};
  if (data.readInt32LE(start-4) !== count) throw Error('Unexpected zone count');
  const rows = Array.from({length:count},(_,id) => {
    const ref = readIndex(data,c);
    const name = pkg.objectName(ref);
    if (id === 0 ? ref !== 0 : ref <= 0 || !/^(Sky)?ZoneInfo\d+$/.test(name))
      throw Error('Invalid zone reference');
    const adjacency = data.readBigUInt64LE(c.offset);
    const second = data.readBigUInt64LE(c.offset+8);
    c.offset += 20; // Last four bytes uninterpreted.
    return {name,adjacency,second};
  });
  if (c.offset !== end || new Set(rows.map(r=>r.name)).size !== rows.length)
    throw Error('Invalid zone table');
  return rows;
}

export function inspectZones(nodes,surfaces,rows) {
  validateTree(nodes);
  const links = rows.map((_,i)=>bit(i)), leaves = new Map(), portals = [];
  const order = [0];
  for (const id of order) {
    const v = nodes[id];
    for (const child of v.links) if (child !== -1) order.push(child);
    for (const [side,zone] of v.pair.entries()) {
      if (!rows[zone]) throw Error('Unknown zone');
      const leaf = v.leaves[side];
      if (leaf === -1) continue;
      if (leaf < 0 || v.links[side] !== -1 || leaves.has(leaf)) throw Error('Invalid leaf');
      leaves.set(leaf,zone);
    }
    const {word,material,ref} = surfaces[v.surface];
    if (word & 0x04000000) {
      const [a,b] = v.pair;
      portals.push({id,ref,material,a,b});
      links[a] |= bit(b);
      links[b] |= bit(a);
    }
  }
  const masks = [];
  for (const id of order.reverse()) {
    const v = nodes[id];
    // The third link contributes to coverage, but is not a point-query branch.
    let mask = v.pair.reduce((m,z)=>z ? m | bit(z) : m,0n);
    for (const child of v.links) if (child !== -1) mask |= masks[child];
    if (mask !== v.mask) throw Error('Subtree mask mismatch at node ' + id);
    masks[id] = mask;
  }
  for (const [id,row] of rows.entries()) {
    if (row.adjacency !== links[id]) throw Error('Adjacency mismatch at zone ' + id);
  }
  for (let i=0;i<leaves.size;i++) if (!leaves.has(i)) throw Error('Gap in leaf indices');
  return {leaves,portals};
}

// Connectivity is an upper bound on graph reachability only, never a visibility test.
export function reachable(rows,start) {
  const seen = new Set([start]);
  for (const id of seen) {
    for (let i=0;i<rows.length;i++) if (rows[id].adjacency & bit(i)) seen.add(i);
  }
  return [...seen].sort((a,b)=>a-b);
}

export function locate(nodes,position,frontOnZero) {
  let id = 0;
  for (let steps=0;steps<nodes.length;steps++) {
    const {p,links,pair,leaves} = nodes[id];
    const d = p[0]*position[0]+p[1]*position[1]+p[2]*position[2]-p[3];
    if (!Number.isFinite(d)) throw Error('Invalid point query');
    const side = Number(frontOnZero ? d >= 0 : d > 0);
    id = links[side];
    if (id === -1) return {zone:pair[side],leaf:leaves[side]};
  }
  throw Error('Point query cycle');
}

export function samples(bytes) {
  if (createHash('sha256').update(bytes).digest('hex') !==
      '093fa0ca9c1e00d0bcf83562fef3e0054696a8e5308827363a784e97b391ebe7')
    throw Error('Expected the V199 T3D export');
  return bytes.toString('latin1').match(/^Begin Actor .*?^End Actor/gms).map(block => {
    const [,type,name] = /^Begin Actor Class=(\S+) Name=(\S+)/.exec(block);
    const region = /^    Region=.*$/m.exec(block)[0];
    const field = key => {
      const match = new RegExp('\\b'+key+'=(-?\\d+)').exec(region);
      return match ? Number(match[1]) : null;
    };
    const xyz = /^    Location=\(X=([^,]+),Y=([^,]+),Z=([^)]+)\)/m.exec(block);
    const zoneObject = /\bZone=\w+'17_22\.(\w+)'/.exec(region)?.[1];
    return {type,name,zoneObject,zone:field('ZoneNumber'),leaf:field('iLeaf'),position:xyz?.slice(1).map(Number)};
  });
}

export function compareActors(nodes,actors,leaves,round,frontOnZero) {
  const byType = new Map();
  const mismatches = [];
  for (const a of actors) {
    const row = byType.get(a.type) ?? {total:0,tested:0,zoneErrors:0,leafTests:0,leafErrors:0,storedZoneErrors:0};
    byType.set(a.type,row);
    row.total++;
    if (a.zone === null || !a.position) continue;
    const hit = locate(nodes,round ? a.position.map(Math.fround) : a.position,frontOnZero);
    row.tested++;
    if (hit.zone !== a.zone) row.zoneErrors++;
    if (hit.zone !== a.zone || (a.leaf !== null && a.leaf >= 0 && hit.leaf !== a.leaf)) {
      mismatches.push({name:a.name,zone:a.zone,leaf:a.leaf,hit});
    }
    if (a.leaf === null || a.leaf < 0) continue;
    if (!leaves.has(a.leaf)) throw Error('Unknown actor leaf');
    row.leafTests++;
    if (hit.leaf !== a.leaf) row.leafErrors++;
    if (leaves.get(a.leaf) !== a.zone) row.storedZoneErrors++;
  }
  return {round,frontOnZero,classes:Object.fromEntries(byType),mismatches};
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  const [map,bundle,t3d,...extra] = process.argv.slice(2);
  if (!t3d || extra.length) throw Error('Expected map bundle Level.t3d');
  const actors = samples(readFileSync(t3d));
  let tree;
  audit(map,bundle,undefined,t => { tree=t; });
  const {data,nodes,surfaces} = tree;
  const rows = table(data,openPackage(map));
  const {leaves,portals} = inspectZones(nodes,surfaces,rows);
  const tests = [false,true].flatMap(round=>[false,true].map(front=>
    compareActors(nodes,actors,leaves,round,front)));
  const zones = rows.map(({name,adjacency,second},id) => {
    if (id) {
      const a = actors.find(a=>a.name===name);
      if (a?.zone!==id || !a.position || leaves.get(a.leaf)!==id ||
          locate(nodes,a.position.map(Math.fround),true).zone!==id) throw Error('Zone actor mismatch');
    }
    return {id,name,neighbors:rows.flatMap((_,i)=>i!==id && (adjacency & bit(i)) ? [i] : []),
      reachable:reachable(rows,id),second:second.toString(16)};
  });
  console.log(JSON.stringify({nodes:nodes.length,leaves:leaves.size,zones,portals,tests},null,2));
}
