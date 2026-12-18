// Private diagnostic asset for the V195 map only. Never include in a release.
import {writeFileSync} from 'node:fs';
import {pathToFileURL} from 'node:url';
import {audit} from './bsp-coordinate-audit.mjs';
import {openPackage} from './unreal-package.mjs';
import {inspectZones,table} from './bsp-zone-audit.mjs';

export function encodePreview({nodes,positions,polygons},portals) {
  const count = polygons.reduce((n,p) => n+p.ids.length,0);
  const bytes = Buffer.alloc(12+nodes.length*36+count*12);
  bytes.write('BZP1');
  bytes.writeUInt32LE(nodes.length,4);
  bytes.writeUInt32LE(count,8);
  let offset = 12;
  const float = x => {
    if (!Number.isFinite(x) || Math.fround(x)!==x) throw Error('Expected native f32');
    offset = bytes.writeFloatLE(x,offset);
  };
  const ids = new Set(portals.map(p=>p.id));
  for (const [i,n] of nodes.entries()) {
    const shell = [327680,262144,16384].some((extent,k) =>
      Math.abs(n.p[k])===1 && n.p[3]===-extent);
    if (shell !== (polygons[i].ref===125)) throw Error('Unexpected shell plane');
    n.p.forEach(float);
    for (const x of [...n.links.slice(0,2),...n.leaves]) offset = bytes.writeInt32LE(x,offset);
    const loop = polygons[i].ids;
    if (loop.length < 3 || loop.length > 255) throw Error('Invalid loop');
    for (const x of [...n.pair,Number(ids.has(i)),loop.length]) offset = bytes.writeUInt8(x,offset);
    for (const id of loop) positions[id].forEach(float);
  }
  if (offset!==bytes.length) throw Error('Invalid size');
  return bytes;
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  const [map,bundle,out,...extra] = process.argv.slice(2);
  if (!out || extra.length) throw Error('Expected map bundle new-file.bzp1');
  let tree;
  audit(map,bundle,undefined,t=>{tree=t;});
  const rows = table(tree.data,openPackage(map));
  const {portals} = inspectZones(tree.nodes,tree.surfaces,rows);
  const bytes = encodePreview(tree,portals);
  writeFileSync(out,bytes,{flag:'wx'});
  console.log(tree.nodes.length,'nodes,',portals.length,'portal nodes,',bytes.length,'bytes');
}
