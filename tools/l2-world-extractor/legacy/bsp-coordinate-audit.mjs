// Read-only evidence for 17_22. A position match is not a face or CSG-order match.
import {createHash} from 'node:crypto';
import {readFileSync} from 'node:fs';
import {join} from 'node:path';
import {pathToFileURL} from 'node:url';
import {readLevelOrder} from './bsp-level.mjs';
import {openPackage} from './unreal-package.mjs';
import {candidateReview} from './bsp-candidate.mjs';
import {prepare} from './bsp-prepare.mjs';
import {inspectModel} from './bsp-model400.mjs';

const source = 'c6fb3504f369d07035e456f132d0e4c3923017824d771011d98cdc3bfbbad4b5';

// Observed layout of Model400 in this specific package only. The two positive
// compact counts delimit consecutive arrays of f32 triples. No node decoding.
function observedPositions(pkg) {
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
  offset += 12 * vectors;
  const points = count();
  if (vectors !== 285 || points !== 4398 || offset + points * 12 !== 56242) {
    throw Error('Unexpected coordinate block');
  }
  return Array.from({length: points}, () => {
    const point = [0, 4, 8].map(i => data.readFloatLE(offset + i));
    if (!point.every(Number.isFinite)) throw Error('Invalid model position');
    offset += 12;
    return point;
  });
}

export const coordinateMethods = Object.freeze({
  candidate: (v, location, pivot) => Math.fround(v + (location - pivot)),
  subtractFirst: (v, location, pivot) => Math.fround(Math.fround(v - pivot) + location),
  roundedOffset: (v, location, pivot) => Math.fround(v + Math.fround(location - pivot)),
  locationOnly: (v, location) => Math.fround(v + location),
});

export function compareCoordinates(brushes, positions) {
  const keys = new Set(positions.map(v => v.join(',')));
  const methods = coordinateMethods;
  const summary = Object.fromEntries(Object.keys(methods).map(key => [key, 0]));
  const contacts = [];
  let corners = 0;
  for (const {ref, polygons, sourceProperties: {location, prePivot}} of brushes) {
    const unique = new Map();
    for (const {vertices} of polygons) {
      for (const point of vertices) unique.set(point.join(','), point);
    }
    corners += unique.size;
    const hits = {ref, corners: unique.size};
    for (const [name, transform] of Object.entries(methods)) {
      hits[name] = 0;
      for (const point of unique.values()) {
        const world = point.map((v, i) => transform(v, location[i], prePivot[i]));
        if (keys.has(world.join(','))) hits[name]++;
      }
      summary[name] += hits[name];
    }
    if ([151, 299, 272, 309, 237, 338].includes(ref)) contacts.push(hits);
  }
  return {corners, summary, contacts};
}

export function audit(input, bundle, onSurface, onTree) {
  const hash = () => createHash('sha256').update(readFileSync(input)).digest('hex');
  if (hash() !== source) throw Error('Unsupported source package');
  const pkg = openPackage(input);
  const read = name => JSON.parse(readFileSync(join(bundle, name)));
  const editable = read('editable.json');
  const candidate = read('candidate.json');
  const fresh = prepare(pkg, source, candidate.policy);
  for (const [file, bytes] of [
    ['geometry.bsp1', fresh.geometry], ['reviewed.bse1', fresh.overlay], ['operations.bin', fresh.ops],
  ]) {
    if (!readFileSync(join(bundle, file)).equals(bytes)) throw Error('Re-export mismatch ' + file);
  }
  if (JSON.stringify(fresh.report) !== JSON.stringify(editable)) throw Error('Source report mismatch');
  const generated = candidateReview(editable, readFileSync(join(bundle, 'geometry.bsp1')),
    read('audit.json'), candidate.policy, candidate.origin);
  if (generated.sourceSha256 !== source || JSON.stringify(candidate) !== JSON.stringify(generated)) {
    throw Error('Candidate mismatch');
  }
  const levels = pkg.exports.flatMap((e, i) =>
    pkg.objectName(e.classRef).split('.').pop() === 'Level' ? [i+1] : []);
  if (levels.length !== 1) throw Error('Expected one Level');
  const {brushRefs} = readLevelOrder(pkg, levels[0]);
  if (brushRefs.length !== editable.brushes.length ||
      editable.brushes.some((b, i) => b.orderIndex !== i || brushRefs[i] !== b.ref)) {
    throw Error('Level array mismatch');
  }
  const positions = observedPositions(pkg);
  const model = pkg.exports[1132];
  const connectivity = inspectModel(pkg.data.subarray(model.dataOffset, model.dataOffset + model.size),
    positions, fresh.report.brushes, onSurface, onTree);
  const result = compareCoordinates(editable.brushes, positions);
  // Report only membership of rounded endpoints. This says nothing about
  // connectivity between them. Inputs are in the regional XYZ frame in metres.
  const endpoints = [
    [22.61, -28.91, 23.96], [26.27, -28.91, 23.96],
    [12.249922332763672, -30.26, 78.85984375], [12.250077514609279, -30.26, 78.85984375],
  ].map(([x, y, z]) => {
    const world = [x, z, y].map((v, i) => Math.fround(v * 100 + candidate.origin[i]));
    return positions.some(point => point.every((v, i) => v === world[i]));
  });
  if (hash() !== source) throw Error('Source changed');
  return {levelBrushes: brushRefs.length, modelPositions: positions.length, endpoints,
    transformsVerified: false, csgOrderVerified: false, ...result, connectivity};
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  const [input, bundle, ...extra] = process.argv.slice(2);
  if (!bundle || extra.length) throw Error('Usage: bsp-coordinate-audit.mjs map.unr bundle');
  console.log(JSON.stringify(audit(input, bundle), null, 2));
}
